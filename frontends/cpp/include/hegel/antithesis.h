#pragma once

#include <functional>
#include <type_traits>
#include <utility>

#include "internal.h"
#include "test_case.h"

/**
 * @brief Running under [Antithesis](https://antithesis.com/).
 *
 * An Antithesis driver sets up the system under test, calls
 * @ref setup_complete, then does its per-timeline setup inside
 * @ref with_faults_paused, so that no fault interrupts the setup, and runs
 * its test. Examples in this documentation assume the alias
 * `namespace gs = hegel::generators;`.
 *
 * @code{.cpp}
    HEGEL_TEST(driver)(hegel::TestCase& tc) {
        // Start the system under test here. This part runs once, before
        // Antithesis takes its snapshot.
        hegel::antithesis::setup_complete();
        // Everything after this point runs again in each timeline.
        Db db = hegel::antithesis::with_faults_paused(
            tc, [](hegel::TestCase& tc) {
                std::optional<Db> db;
                while (!(db = Db::connect("db:5432"))) {
                    std::this_thread::sleep_for(
                        std::chrono::milliseconds(100));
                }
                auto rows = tc.draw(gs::integers<int>(
                    {.min_value = 0, .max_value = 10}));
                for (int key = 0; key < rows; ++key) {
                    db->insert(key, tc.draw(gs::text()));
                }
                return std::move(*db);
            });
        // Run the state machines against db.
    }
 * @endcode
 */
namespace hegel::antithesis {

    /**
     * @brief Tell Antithesis that setup is over, then wait for the fuzzing
     * campaign to start.
     *
     * Call it when the system under test is up. Everything before the call
     * runs once and all timelines share it. Everything after the call runs
     * again in each timeline.
     *
     * On tenants that run Antithesis 69 or later, this function returns
     * when the first Antithesis rollout starts, which marks the start of
     * the fuzzing campaign. A later call, or a call from a process that
     * starts after the first rollout, returns immediately. On older
     * tenants, or under `snouty validate`, it reports that setup is complete
     * and returns immediately. Outside Antithesis it does nothing.
     *
     * If it cannot report that setup is complete, or cannot watch for the
     * first rollout, it writes the error to stderr and returns without
     * waiting.
     */
    void setup_complete();

    /**
     * @brief Run @p f with fault injection paused.
     *
     * Use it for per-timeline setup, or for a check that must observe the
     * system under test with no fault in the middle of it. @p f gets @p tc,
     * so that it can draw. Fault injection resumes when @p f returns or
     * throws. Outside Antithesis this function only runs @p f.
     *
     * A pause stops new faults and heals the faults that are active, but
     * the system under test can need time to recover: nodes can be
     * restarting and connections retrying. Write @p f so that it waits
     * until the system is ready, for example by retrying its first request.
     * Do not assume that the system is ready.
     *
     * @code{.cpp}
        HEGEL_TEST(driver)(hegel::TestCase& tc) {
            Db db = hegel::antithesis::with_faults_paused(
                tc, [](hegel::TestCase& tc) {
                    // The database can be recovering from a healed fault.
                    std::optional<Db> db;
                    while (!(db = Db::connect("db:5432"))) {
                        std::this_thread::sleep_for(
                            std::chrono::milliseconds(100));
                    }
                    auto rows = tc.draw(gs::integers<int>(
                        {.min_value = 0, .max_value = 10}));
                    for (int key = 0; key < rows; ++key) {
                        db->insert(key, tc.draw(gs::text()));
                    }
                    return std::move(*db);
                });
            // Run the state machines against db.
        }
     * @endcode
     *
     * If the Antithesis fault-control program cannot pause or resume
     * faults, the call throws a @c std::invalid_argument. This is a usage
     * error, not a failing test case: hegel::test() lets it propagate. If
     * the pause fails, @p f does not run. If @p f throws, its exception
     * propagates, also when the resume then fails.
     *
     * @param tc The current test case. @p f gets it.
     * @param f The function to run, called as `f(tc)`.
     * @return The value that @p f returns.
     */
    template <class F>
    auto with_faults_paused(TestCase& tc, F&& f)
        -> std::invoke_result_t<F, TestCase&> {
        using R = std::invoke_result_t<F, TestCase&>;
        internal::pause_faults(tc);
        auto run = [&]() -> R {
            try {
                return std::invoke(std::forward<F>(f), tc);
            } catch (...) {
                internal::unpause_faults_after_exception(tc);
                throw;
            }
        };
        if constexpr (std::is_void_v<R>) {
            run();
            internal::unpause_faults(tc);
        } else {
            R result = run();
            internal::unpause_faults(tc);
            return std::forward<R>(result);
        }
    }

} // namespace hegel::antithesis

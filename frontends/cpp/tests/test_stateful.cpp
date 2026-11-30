#include <gtest/gtest.h>
#include <hegel/hegel.h>

#include <ApprovalTests.hpp>

#include <atomic>
#include <limits>
#include <memory>
#include <mutex>
#include <regex>
#include <set>
#include <sstream>
#include <stdexcept>
#include <string>
#include <thread>
#include <utility>
#include <vector>

#include "common/approvals.h"

namespace gs = hegel::generators;
namespace hs = hegel::stateful;

using ApprovalTests::Approvals;
using hegel::tests::common::scrub_blob;
using hegel::tests::common::scrub_concurrent_report;

TEST(Pools, PoolsRoundTrip) {
    hegel::test([](hegel::TestCase& tc) {
        hegel::stateful::Pool<int> pool = hegel::stateful::Pool<int>(tc);
        std::set<int> original_set =
            tc.draw(gs::sets(gs::integers<int>(), {.max_size = 10}));

        for (int num : original_set) {
            pool.add(num);
        }

        std::set<int> returned_set;
        for (int i = 0; i < original_set.size(); i++) {
            returned_set.insert(
                tc.draw(hegel::stateful::values_consumed(pool)));
        }

        assert(original_set == returned_set);
    });
}

TEST(Pools, PoolsNoConsume) {
    hegel::test([](hegel::TestCase& tc) {
        hegel::stateful::Pool<int> pool = hegel::stateful::Pool<int>(tc);
        uint8_t sz = tc.draw(gs::integers<uint8_t>());
        std::set<int> original_set =
            tc.draw(gs::sets(gs::integers<int>(), {.max_size = sz}));

        for (int num : original_set) {
            pool.add(num);
        }

        for (int i = 0; i < original_set.size(); i++) {
            tc.draw(hegel::stateful::values_reusable(pool));
        }

        assert(pool.size() == original_set.size());
    });
}

TEST(Pools, DrawFromEmptyPool) {
    hegel::test([](hegel::TestCase& tc) {
        hegel::stateful::Pool<int> pool = hegel::stateful::Pool<int>(tc);
        // A draw from an empty reusable pool rejects the case. The boolean
        // gate lets other cases complete, so the run stays satisfiable.
        if (tc.draw(gs::booleans())) {
            tc.draw(hegel::stateful::values_reusable(pool));
        }
    });
}

// A filtered consuming draw puts back the values its predicate rejected, so
// they can be drawn again; only the value it returns leaves the pool.
TEST(Pools, FilteredConsumeRestoresRejectedValues) {
    int completed_after_rejection = 0;
    hegel::test(
        [&](hegel::TestCase& tc) {
            hegel::stateful::Pool<int> pool(tc);
            pool.add(1);
            pool.add(2);
            pool.add(3);
            int calls = 0;
            int even = tc.draw(hegel::stateful::values_consumed(pool).filter(
                [&calls](const int& x) {
                    calls++;
                    return x % 2 == 0;
                }));
            EXPECT_EQ(even, 2);
            EXPECT_EQ(pool.size(), 2u);
            int a = tc.draw(hegel::stateful::values_consumed(pool));
            int b = tc.draw(hegel::stateful::values_consumed(pool));
            EXPECT_EQ(a + b, 4);
            if (calls > 1) {
                completed_after_rejection++;
            }
        },
        hegel::Settings{.test_cases = 100,
                        .database = hegel::Database::disabled()});
    EXPECT_GT(completed_after_rejection, 0);
}

// A filtered consuming draw whose predicate rejects every attempt rejects the
// test case.
TEST(Pools, FilteredConsumeWithNoAcceptableValueRejects) {
    hegel::test(
        [](hegel::TestCase& tc) {
            hegel::stateful::Pool<int> pool(tc);
            pool.add(1);
            pool.add(2);
            pool.add(3);
            if (tc.draw(gs::booleans())) {
                (void)tc.draw(hegel::stateful::values_consumed(pool).filter(
                    [](const int&) { return false; }));
                throw std::runtime_error("the filter returned a value");
            }
        },
        hegel::Settings{.test_cases = 50,
                        .database = hegel::Database::disabled()});
}

TEST(Pools, FilteredConsumeRestoresValuesWhenThePredicateThrows) {
    int checked = 0;
    hegel::test(
        [&](hegel::TestCase& tc) {
            hegel::stateful::Pool<int> pool(tc);
            pool.add(1);
            pool.add(2);
            pool.add(3);
            bool threw = false;
            bool drained = false;
            tc.repeat([&] {
                if (drained) {
                    return;
                }
                if (threw) {
                    int a = tc.draw(hegel::stateful::values_consumed(pool));
                    int b = tc.draw(hegel::stateful::values_consumed(pool));
                    int c = tc.draw(hegel::stateful::values_consumed(pool));
                    EXPECT_EQ(a + b + c, 6);
                    checked++;
                    drained = true;
                    return;
                }
                int calls = 0;
                (void)tc.draw(hegel::stateful::values_consumed(pool).filter(
                    [&](const int&) {
                        if (++calls == 2) {
                            threw = true;
                            tc.reject();
                        }
                        return false;
                    }));
            });
        },
        hegel::Settings{
            .test_cases = 10,
            .database = hegel::Database::disabled(),
            .suppress_health_check = {hegel::HealthCheck::TooSlow}});
    EXPECT_GT(checked, 0);
}

TEST(Pools, FilteredReuseKeepsEveryValue) {
    hegel::test(
        [](hegel::TestCase& tc) {
            hegel::stateful::Pool<int> pool(tc);
            pool.add(1);
            pool.add(2);
            int even = tc.draw(hegel::stateful::values_reusable(pool).filter(
                [](const int& x) { return x % 2 == 0; }));
            EXPECT_EQ(even, 2);
            EXPECT_EQ(pool.size(), 2u);
        },
        hegel::Settings{.test_cases = 50,
                        .database = hegel::Database::disabled()});
}

namespace {
    struct Stack : hegel::stateful::StateMachine<Stack, std::vector<int>> {
        Stack() : StateMachine({.initial_state = {}}) {}
        std::vector<hegel::stateful::Rule<Stack>> rules() {
            return {
                hegel::stateful::Rule<Stack>("push",
                                             [](hegel::TestCase& tc, Stack& m) {
                                                 m.state.push_back(tc.draw(
                                                     gs::integers<int>()));
                                             }),
                hegel::stateful::Rule<Stack>("pop",
                                             [](hegel::TestCase& tc, Stack& m) {
                                                 tc.assume(!m.state.empty());
                                                 m.state.pop_back();
                                             }),
            };
        }
    };

    struct Empty : hegel::stateful::StateMachine<Empty, int> {
        Empty() : StateMachine({.initial_state = 0}) {}
        std::vector<hegel::stateful::Rule<Empty>> rules() { return {}; }
    };

    struct Looping : hegel::stateful::StateMachine<Looping, int> {
        explicit Looping(int* repetitions)
            : StateMachine({.initial_state = 0}), repetitions(repetitions) {}
        int* repetitions;
        std::vector<hegel::stateful::Rule<Looping>> rules() {
            return {hegel::stateful::Rule<Looping>(
                "loop", [](hegel::TestCase& tc, Looping& m) {
                    tc.repeat([&] {
                        (void)tc.draw(gs::booleans());
                        (*m.repetitions)++;
                    });
                })};
        }
    };

    struct BoundedCounter : hegel::stateful::StateMachine<BoundedCounter, int> {
        BoundedCounter() : StateMachine({.initial_state = 0}) {}
        std::vector<hegel::stateful::Rule<BoundedCounter>> rules() {
            return {hegel::stateful::Rule<BoundedCounter>(
                "inc",
                [](hegel::TestCase&, BoundedCounter& m) { m.state += 1; })};
        }
        std::vector<hegel::stateful::Invariant<BoundedCounter>> invariants() {
            return {hegel::stateful::Invariant<BoundedCounter>(
                "bounded", [](const BoundedCounter& m) {
                    if (m.state >= 2) {
                        throw std::runtime_error("bound violated");
                    }
                })};
        }
    };

    struct StoppingCounter
        : hegel::stateful::StateMachine<StoppingCounter, int> {
        StoppingCounter() : StateMachine({.initial_state = 0}) {}
        std::vector<hegel::stateful::Rule<StoppingCounter>> rules() {
            return {hegel::stateful::Rule<StoppingCounter>(
                "inc", [](hegel::TestCase&, StoppingCounter& m) {
                    m.state += 1;
                    if (m.state >= 100) {
                        throw std::runtime_error("done");
                    }
                })};
        }
    };

    // The live set is the state. The pool is a member instead: it is tied to
    // a test case, and can be neither copied nor rendered.
    struct Allocator : hegel::stateful::StateMachine<Allocator, std::set<int>> {
        hegel::stateful::Pool<int> handles;
        int next_handle = 0;

        explicit Allocator(hegel::TestCase& tc)
            : StateMachine({.initial_state = {}}), handles(tc) {}

        std::vector<hegel::stateful::Rule<Allocator>> rules() {
            return {
                hegel::stateful::Rule<Allocator>(
                    "alloc",
                    [](hegel::TestCase&, Allocator& m) {
                        int h = m.next_handle++;
                        m.handles.add(h);
                        m.state.insert(h);
                    }),
                hegel::stateful::Rule<Allocator>(
                    "free",
                    [](hegel::TestCase& tc, Allocator& m) {
                        int h = tc.draw(
                            hegel::stateful::values_consumed(m.handles));
                        m.state.erase(h);
                    }),
            };
        }
        std::vector<hegel::stateful::Invariant<Allocator>> invariants() {
            return {hegel::stateful::Invariant<Allocator>(
                "sizes_agree", [](const Allocator& m) {
                    if (m.handles.size() != m.state.size()) {
                        throw std::runtime_error("pool and live set diverged");
                    }
                })};
        }
    };

    struct Adder : hegel::stateful::StateMachine<Adder, int> {
        Adder() : StateMachine({.initial_state = 0}) {}
        std::vector<hegel::stateful::Rule<Adder>> rules() {
            return {hegel::stateful::Rule<Adder>(
                "step", [](hegel::TestCase& tc, Adder& m) {
                    m.state += tc.draw(
                        "amount",
                        gs::integers<int>({.min_value = 1, .max_value = 9}));
                })};
        }
    };

    struct SampledInvariantMachine
        : hs::StateMachine<SampledInvariantMachine, int> {
        std::shared_ptr<std::atomic<int64_t>> rules_run;
        std::shared_ptr<std::atomic<int64_t>> invariants_run;

        SampledInvariantMachine(
            std::shared_ptr<std::atomic<int64_t>> rules_run,
            std::shared_ptr<std::atomic<int64_t>> invariants_run)
            : StateMachine({.initial_state = 0}),
              rules_run(std::move(rules_run)),
              invariants_run(std::move(invariants_run)) {}

        std::vector<hs::Rule<SampledInvariantMachine>> rules() {
            return {hs::Rule<SampledInvariantMachine>(
                "count_rule", [](hegel::TestCase&, SampledInvariantMachine& m) {
                    m.rules_run->fetch_add(1, std::memory_order_relaxed);
                })};
        }

        std::vector<hs::Invariant<SampledInvariantMachine>> invariants() {
            return {hs::Invariant<SampledInvariantMachine>(
                "count_invariant", [](const SampledInvariantMachine& m) {
                    m.invariants_run->fetch_add(1, std::memory_order_relaxed);
                })};
        }
    };

    struct BreakOnceMachine : hs::StateMachine<BreakOnceMachine, bool> {
        BreakOnceMachine() : StateMachine({.initial_state = false}) {}

        std::vector<hs::Rule<BreakOnceMachine>> rules() {
            return {hs::Rule<BreakOnceMachine>(
                "break_it",
                [](hegel::TestCase&, BreakOnceMachine& m) { m.state = true; })};
        }

        std::vector<hs::Invariant<BreakOnceMachine>> invariants() {
            return {hs::Invariant<BreakOnceMachine>(
                "not_broken", [](const BreakOnceMachine& m) {
                    if (m.state) {
                        throw std::runtime_error("machine is broken");
                    }
                })};
        }
    };

    // Declares one invariant that pauses faults and one that does not; the
    // flag is stored on the invariant, so both run through the same checks.
    struct PausingMachine : hs::StateMachine<PausingMachine, int> {
        std::shared_ptr<std::atomic<int64_t>> paused_runs;
        std::shared_ptr<std::atomic<int64_t>> unpaused_runs;

        PausingMachine(std::shared_ptr<std::atomic<int64_t>> paused_runs,
                       std::shared_ptr<std::atomic<int64_t>> unpaused_runs)
            : StateMachine({.initial_state = 0}),
              paused_runs(std::move(paused_runs)),
              unpaused_runs(std::move(unpaused_runs)) {}

        std::vector<hs::Rule<PausingMachine>> rules() {
            return {hs::Rule<PausingMachine>(
                "inc", [](hegel::TestCase&, PausingMachine& m) { m.state++; })};
        }

        std::vector<hs::Invariant<PausingMachine>> invariants() {
            return {
                hs::Invariant<PausingMachine>(
                    {.name = "paused",
                     .pause_faults = true,
                     .invariant =
                         [](const PausingMachine& m) {
                             m.paused_runs->fetch_add(
                                 1, std::memory_order_relaxed);
                         }}),
                hs::Invariant<PausingMachine>(
                    "unpaused",
                    [](const PausingMachine& m) {
                        m.unpaused_runs->fetch_add(1,
                                                   std::memory_order_relaxed);
                    }),
            };
        }
    };

    // Its pausing invariant throws once a rule has run, so the unpause runs
    // while the violation unwinds.
    struct PausingBreakOnceMachine
        : hs::StateMachine<PausingBreakOnceMachine, bool> {
        PausingBreakOnceMachine() : StateMachine({.initial_state = false}) {}

        std::vector<hs::Rule<PausingBreakOnceMachine>> rules() {
            return {hs::Rule<PausingBreakOnceMachine>(
                "break_it", [](hegel::TestCase&, PausingBreakOnceMachine& m) {
                    m.state = true;
                })};
        }

        std::vector<hs::Invariant<PausingBreakOnceMachine>> invariants() {
            return {hs::Invariant<PausingBreakOnceMachine>(
                {.name = "not_broken",
                 .pause_faults = true,
                 .invariant = [](const PausingBreakOnceMachine& m) {
                     if (m.state) {
                         throw std::runtime_error("machine is broken");
                     }
                 }})};
        }
    };

    // Overflows at 12, so a failing sequence is short enough to read whole.
    struct Counter : hegel::stateful::StateMachine<Counter, int> {
        Counter() : StateMachine({.initial_state = 0}) {}
        std::vector<hegel::stateful::Rule<Counter>> rules() {
            return {hegel::stateful::Rule<Counter>(
                "add", [](hegel::TestCase& tc, Counter& m) {
                    m.state += tc.draw(
                        "amount",
                        gs::integers<int>({.min_value = 1, .max_value = 9}));
                    if (m.state >= 12) {
                        throw std::runtime_error("counter overflowed");
                    }
                })};
        }
    };

    std::string capture_counter_failure() {
        testing::internal::CaptureStderr();
        try {
            hegel::test(
                [](hegel::TestCase& tc) {
                    Counter machine;
                    hegel::stateful::run(machine, tc, {.step_count = 5});
                },
                hegel::Settings{.seed = 1,
                                .derandomize = false,
                                .database = hegel::Database::disabled()});
        } catch (const std::exception&) { // NOLINT(bugprone-empty-catch)
            // The report is what this asserts on; the re-raise is not.
        }
        return testing::internal::GetCapturedStderr();
    }

    // Counts how often each rule ran in one test case: `state` is
    // {light, heavy}.
    struct LightHeavy : hs::StateMachine<LightHeavy, std::pair<int, int>> {
        double light_weight;

        explicit LightHeavy(double light_weight)
            : StateMachine({.initial_state = {0, 0}}),
              light_weight(light_weight) {}

        std::vector<hs::Rule<LightHeavy>> rules() {
            return {
                hs::Rule<LightHeavy>(
                    "light", light_weight,
                    [](hegel::TestCase&, LightHeavy& m) { m.state.first++; }),
                hs::Rule<LightHeavy>(
                    "heavy", 20.0,
                    [](hegel::TestCase&, LightHeavy& m) { m.state.second++; }),
            };
        }
    };

    struct AlwaysCheckedInvariantMachine
        : hs::StateMachine<AlwaysCheckedInvariantMachine, int> {
        std::shared_ptr<std::atomic<int64_t>> rules_run;
        std::shared_ptr<std::atomic<int64_t>> invariants_run;

        AlwaysCheckedInvariantMachine(
            std::shared_ptr<std::atomic<int64_t>> rules_run,
            std::shared_ptr<std::atomic<int64_t>> invariants_run)
            : StateMachine({.initial_state = 0}),
              rules_run(std::move(rules_run)),
              invariants_run(std::move(invariants_run)) {}

        std::vector<hs::Rule<AlwaysCheckedInvariantMachine>> rules() {
            return {hs::Rule<AlwaysCheckedInvariantMachine>(
                "count_rule",
                [](hegel::TestCase&, AlwaysCheckedInvariantMachine& m) {
                    m.rules_run->fetch_add(1, std::memory_order_relaxed);
                })};
        }

        std::vector<hs::Invariant<AlwaysCheckedInvariantMachine>> invariants() {
            return {hs::Invariant<AlwaysCheckedInvariantMachine>(
                "count_invariant", true,
                [](const AlwaysCheckedInvariantMachine& m) {
                    m.invariants_run->fetch_add(1, std::memory_order_relaxed);
                })};
        }
    };
} // namespace

TEST(Stateful, BasicRun) {
    hegel::test([](hegel::TestCase& tc) {
        Stack machine;
        hegel::stateful::run(machine, tc);
    });
}

// A rule whose repeat() loop the engine ends ends the test case, as passing:
// neither the rest of the sequence nor the code after run() runs.
TEST(Stateful, LoopEndingInsideARuleEndsTheCase) {
    int repetitions = 0;
    int returned_after_looping = 0;
    hegel::test(
        [&](hegel::TestCase& tc) {
            int before = repetitions;
            Looping machine(&repetitions);
            hegel::stateful::run(machine, tc);
            if (repetitions > before) {
                returned_after_looping++;
            }
        },
        hegel::Settings{.test_cases = 20,
                        .database = hegel::Database::disabled()});
    EXPECT_EQ(returned_after_looping, 0);
    EXPECT_GT(repetitions, 0);
}

TEST(Stateful, EmptyRulesThrows) {
    EXPECT_THROW(hegel::test([](hegel::TestCase& tc) {
                     Empty machine;
                     hegel::stateful::run(machine, tc);
                 }),
                 std::invalid_argument);
}

TEST(Stateful, InvariantViolationReported) {
    testing::internal::CaptureStderr();
    EXPECT_THROW(hegel::test(
                     [](hegel::TestCase& tc) {
                         BoundedCounter machine;
                         hegel::stateful::run(machine, tc);
                     },
                     hegel::Settings{.database = hegel::Database::disabled()}),
                 std::runtime_error);
    std::string output = testing::internal::GetCapturedStderr();
    EXPECT_NE(output.find("Checking invariants on the initial state.\n"),
              std::string::npos)
        << output;
    EXPECT_NE(output.find("Step 1: inc {\n}\n"), std::string::npos) << output;
    EXPECT_NE(output.find("Invariant bounded failed:\n"), std::string::npos)
        << output;
}

// The engine stops each case after at most RunParams::step_count steps, so
// a rule that fails only on step 100 never gets there.
TEST(Stateful, StepCountCapsStepsPerCase) {
    hegel::test(
        [](hegel::TestCase& tc) {
            StoppingCounter machine;
            hegel::stateful::run(machine, tc, {.step_count = 5});
        },
        hegel::Settings{.database = hegel::Database::disabled()});
}

TEST(Stateful, StepCountBelowOneThrows) {
    EXPECT_THROW(hegel::test(
                     [](hegel::TestCase& tc) {
                         Stack machine;
                         hegel::stateful::run(machine, tc, {.step_count = 0});
                     },
                     hegel::Settings{.database = hegel::Database::disabled()}),
                 std::invalid_argument);
}

// Swarm testing disables one of the two rules in many cases, so no aggregate
// ratio is meaningful; in a case where both ran, the 20:1 hint itself shows.
TEST(Stateful, WeightedRulesAreOfferedMoreOften) {
    auto cases = std::make_shared<std::vector<std::pair<int, int>>>();
    hegel::test(
        [cases](hegel::TestCase& tc) {
            LightHeavy machine(1.0);
            hs::run(machine, tc);
            cases->push_back(machine.state);
        },
        hegel::Settings{.test_cases = 100,
                        .derandomize = true,
                        .database = hegel::Database::disabled()});
    bool dominated = false;
    std::string seen;
    for (const auto& [light, heavy] : *cases) {
        seen += std::to_string(heavy) + ":" + std::to_string(light) + " ";
        dominated |= light > 0 && heavy >= 10 * light;
    }
    EXPECT_TRUE(dominated)
        << "expected a case where both rules ran and the weight-20 rule "
           "dominated: "
        << seen;
}

TEST(Stateful, InvalidRuleWeightsAreRejected) {
    for (double weight : {0.0, -1.0, std::numeric_limits<double>::infinity(),
                          std::numeric_limits<double>::quiet_NaN()}) {
        EXPECT_THROW(
            hegel::test(
                [weight](hegel::TestCase& tc) {
                    LightHeavy machine(weight);
                    hs::run(machine, tc);
                },
                hegel::Settings{.database = hegel::Database::disabled()}),
            std::invalid_argument)
            << weight;
    }
}

TEST(Stateful, AlwaysCheckedInvariantsRunAfterEveryStep) {
    auto rules_run = std::make_shared<std::atomic<int64_t>>(0);
    auto invariants_run = std::make_shared<std::atomic<int64_t>>(0);
    hegel::test(
        [rules_run, invariants_run](hegel::TestCase& tc) {
            AlwaysCheckedInvariantMachine machine(rules_run, invariants_run);
            hs::run(machine, tc);
        },
        hegel::Settings{.test_cases = 20,
                        .database = hegel::Database::disabled()});
    int64_t rule_count = rules_run->load(std::memory_order_relaxed);
    int64_t invariant_count = invariants_run->load(std::memory_order_relaxed);
    EXPECT_GT(rule_count, 0);
    EXPECT_GE(invariant_count, rule_count)
        << "expected the always-checked invariant to run after every step ("
        << rule_count << " steps), ran " << invariant_count << " times";
}

TEST(Stateful, PoolAsState) {
    hegel::test([](hegel::TestCase& tc) {
        Allocator machine(tc);
        hegel::stateful::run(machine, tc);
    });
}

TEST(Stateful, InvariantsAreSampledRatherThanRunAfterEveryRule) {
    auto rules_run = std::make_shared<std::atomic<int64_t>>(0);
    auto invariants_run = std::make_shared<std::atomic<int64_t>>(0);
    hegel::test(
        [rules_run, invariants_run](hegel::TestCase& tc) {
            SampledInvariantMachine machine(rules_run, invariants_run);
            hs::run(machine, tc);
        },
        hegel::Settings{.test_cases = 20,
                        .database = hegel::Database::disabled()});

    int64_t rule_count = rules_run->load(std::memory_order_relaxed);
    int64_t invariant_count = invariants_run->load(std::memory_order_relaxed);
    EXPECT_GE(invariant_count, 2);
    EXPECT_LT(invariant_count, rule_count / 4)
        << "expected sampled invariant runs (" << invariant_count
        << ") to stay far below rule runs (" << rule_count << ")";
}

TEST(Stateful, PersistentViolationsAreAlwaysCaughtDespiteSampling) {
    EXPECT_THROW(hegel::test(
                     [](hegel::TestCase& tc) {
                         BreakOnceMachine machine;
                         hs::run(machine, tc);
                     },
                     hegel::Settings{.database = hegel::Database::disabled()}),
                 std::runtime_error);
}

TEST(Stateful, InvariantPauseFaultsDefaultsToOff) {
    hs::Invariant<PausingMachine> plain("plain", [](const PausingMachine&) {});
    hs::Invariant<PausingMachine> pausing(
        {.name = "pausing",
         .pause_faults = true,
         .invariant = [](const PausingMachine&) {}});
    hs::Invariant<PausingMachine> both(
        {.name = "both",
         .always_check = true,
         .pause_faults = true,
         .invariant = [](const PausingMachine&) {}});
    EXPECT_FALSE(plain.pause_faults());
    EXPECT_FALSE(plain.always_check());
    EXPECT_TRUE(pausing.pause_faults());
    EXPECT_FALSE(pausing.always_check());
    EXPECT_TRUE(both.pause_faults());
    EXPECT_TRUE(both.always_check());
}

TEST(Stateful, PausingInvariantsRunLikeOtherInvariants) {
    auto paused_runs = std::make_shared<std::atomic<int64_t>>(0);
    auto unpaused_runs = std::make_shared<std::atomic<int64_t>>(0);
    hegel::test(
        [paused_runs, unpaused_runs](hegel::TestCase& tc) {
            PausingMachine machine(paused_runs, unpaused_runs);
            hs::run(machine, tc, {.step_count = 20});
        },
        hegel::Settings{.test_cases = 20,
                        .database = hegel::Database::disabled()});

    EXPECT_GE(paused_runs->load(std::memory_order_relaxed), 2);
    EXPECT_GE(unpaused_runs->load(std::memory_order_relaxed), 2);
}

TEST(Stateful, ThrowingPausingInvariantIsReported) {
    testing::internal::CaptureStderr();
    std::string message;
    EXPECT_THROW(
        try {
            hegel::test(
                [](hegel::TestCase& tc) {
                    PausingBreakOnceMachine machine;
                    hs::run(machine, tc);
                },
                hegel::Settings{.database = hegel::Database::disabled()});
        } catch (const std::runtime_error& error) {
            message = error.what();
            throw;
        },
        std::runtime_error);
    std::string output = testing::internal::GetCapturedStderr();
    EXPECT_NE(output.find("Invariant not_broken failed:\n"), std::string::npos)
        << output;
    EXPECT_NE(message.find("machine is broken"), std::string::npos) << message;
}

TEST(Stateful, VerboseNestsDrawsAndHidesStopDecision) {
    testing::internal::CaptureStderr();
    hegel::test(
        [](hegel::TestCase& tc) {
            Adder machine;
            hegel::stateful::run(machine, tc, {.step_count = 3});
        },
        hegel::Settings{.test_cases = 1,
                        .verbosity = hegel::Verbosity::Verbose,
                        .seed = 3,
                        .derandomize = false,
                        .database = hegel::Database::disabled()});
    std::string out = testing::internal::GetCapturedStderr();
    Approvals::verify(out, scrub_blob());
}

TEST(Stateful, FailureReportNamesTheFailingRule) {
    Approvals::verify(capture_counter_failure(), scrub_blob());
}

namespace {
    struct ConcurrentCounter : hs::ConcurrentStateMachine<ConcurrentCounter> {
        std::atomic<int64_t> value{0};

        std::vector<hs::ConcurrentRule<ConcurrentCounter>> rules() {
            return {
                hs::ConcurrentRule<ConcurrentCounter>(
                    {.name = "increment",
                     .weight = 2.0,
                     .step =
                         [](hegel::TestCase&, ConcurrentCounter& m) {
                             m.value.fetch_add(1, std::memory_order_seq_cst);
                         }}),
                hs::ConcurrentRule<ConcurrentCounter>(
                    "decrement",
                    [](hegel::TestCase& tc, ConcurrentCounter& m) {
                        tc.assume(m.value.load(std::memory_order_seq_cst) > 0);
                        m.value.fetch_sub(1, std::memory_order_seq_cst);
                    }),
            };
        }

        std::vector<hs::Invariant<ConcurrentCounter>> invariants() {
            return {hs::Invariant<ConcurrentCounter>(
                "non_negative", [](const ConcurrentCounter& m) {
                    EXPECT_GE(m.value.load(std::memory_order_seq_cst), 0);
                })};
        }
    };

    struct Grouped : hs::ConcurrentStateMachine<Grouped> {
        mutable std::mutex mutex;
        std::vector<std::string> log;

        std::vector<hs::ConcurrentRule<Grouped>> rules() {
            return {
                hs::ConcurrentRule<Grouped>(
                    "alpha", {"letters"},
                    [](hegel::TestCase&, Grouped& m) {
                        std::lock_guard<std::mutex> lock(m.mutex);
                        m.log.push_back("alpha");
                    }),
                hs::ConcurrentRule<Grouped>(
                    "beta", {"letters"},
                    [](hegel::TestCase& tc, Grouped& m) {
                        int8_t n = tc.draw(gs::integers<int8_t>());
                        tc.assume(n != 0);
                        std::lock_guard<std::mutex> lock(m.mutex);
                        m.log.push_back("beta");
                    }),
                hs::ConcurrentRule<Grouped>(
                    "one", {"numbers"},
                    [](hegel::TestCase&, Grouped& m) {
                        std::lock_guard<std::mutex> lock(m.mutex);
                        m.log.push_back("one");
                    }),
                hs::ConcurrentRule<Grouped>(
                    "anonymous",
                    [](hegel::TestCase&, Grouped& m) {
                        std::lock_guard<std::mutex> lock(m.mutex);
                        m.log.push_back("anonymous");
                    }),
            };
        }

        std::vector<hs::Invariant<Grouped>> invariants() {
            return {
                hs::Invariant<Grouped>("log_is_bounded", [](const Grouped& m) {
                    std::lock_guard<std::mutex> lock(m.mutex);
                    EXPECT_LE(m.log.size(), 100000);
                })};
        }
    };

    struct PoolMachine : hs::ConcurrentStateMachine<PoolMachine> {
        hs::ConcurrentPool<int64_t> pool;
        std::atomic<int64_t> next{0};

        explicit PoolMachine(hegel::TestCase& tc) : pool(tc) {}

        std::vector<hs::ConcurrentRule<PoolMachine>> rules() {
            return {
                hs::ConcurrentRule<PoolMachine>(
                    "add",
                    [](hegel::TestCase& tc, PoolMachine& m) {
                        m.pool.add(
                            tc, m.next.fetch_add(1, std::memory_order_seq_cst));
                    }),
                hs::ConcurrentRule<PoolMachine>(
                    "reuse",
                    [](hegel::TestCase& tc, PoolMachine& m) {
                        int64_t value = tc.draw(hs::values_reusable(m.pool));
                        EXPECT_GE(value, 0);
                    }),
                hs::ConcurrentRule<PoolMachine>(
                    "consume",
                    [](hegel::TestCase& tc, PoolMachine& m) {
                        int64_t value = tc.draw(hs::values_consumed(m.pool));
                        EXPECT_GE(value, 0);
                    }),
            };
        }

        std::vector<hs::Invariant<PoolMachine>> invariants() {
            return {hs::Invariant<PoolMachine>(
                "pool_is_bounded", [](const PoolMachine& m) {
                    EXPECT_LE(m.pool.size(), 100000);
                })};
        }
    };

    struct ConcurrentSampledInvariantMachine
        : hs::ConcurrentStateMachine<ConcurrentSampledInvariantMachine> {
        std::shared_ptr<std::atomic<int64_t>> rules_run;
        std::shared_ptr<std::atomic<int64_t>> invariants_run;

        ConcurrentSampledInvariantMachine(
            std::shared_ptr<std::atomic<int64_t>> rules_run,
            std::shared_ptr<std::atomic<int64_t>> invariants_run)
            : rules_run(std::move(rules_run)),
              invariants_run(std::move(invariants_run)) {}

        std::vector<hs::ConcurrentRule<ConcurrentSampledInvariantMachine>>
        rules() {
            return {hs::ConcurrentRule<ConcurrentSampledInvariantMachine>(
                "count_rule",
                [](hegel::TestCase&, ConcurrentSampledInvariantMachine& m) {
                    m.rules_run->fetch_add(1, std::memory_order_relaxed);
                })};
        }

        std::vector<hs::Invariant<ConcurrentSampledInvariantMachine>>
        invariants() {
            return {hs::Invariant<ConcurrentSampledInvariantMachine>(
                "count_invariant",
                [](const ConcurrentSampledInvariantMachine& m) {
                    m.invariants_run->fetch_add(1, std::memory_order_relaxed);
                })};
        }
    };

    struct ConcurrentPausingMachine
        : hs::ConcurrentStateMachine<ConcurrentPausingMachine> {
        std::shared_ptr<std::atomic<int64_t>> paused_runs;
        std::shared_ptr<std::atomic<int64_t>> unpaused_runs;
        std::atomic<int64_t> value{0};

        ConcurrentPausingMachine(
            std::shared_ptr<std::atomic<int64_t>> paused_runs,
            std::shared_ptr<std::atomic<int64_t>> unpaused_runs)
            : paused_runs(std::move(paused_runs)),
              unpaused_runs(std::move(unpaused_runs)) {}

        std::vector<hs::ConcurrentRule<ConcurrentPausingMachine>> rules() {
            return {hs::ConcurrentRule<ConcurrentPausingMachine>(
                "inc", [](hegel::TestCase&, ConcurrentPausingMachine& m) {
                    m.value.fetch_add(1, std::memory_order_relaxed);
                })};
        }

        std::vector<hs::Invariant<ConcurrentPausingMachine>>
        invariants() const {
            return {
                hs::Invariant<ConcurrentPausingMachine>(
                    {.name = "paused",
                     .pause_faults = true,
                     .invariant =
                         [](const ConcurrentPausingMachine& m) {
                             m.paused_runs->fetch_add(
                                 1, std::memory_order_relaxed);
                         }}),
                hs::Invariant<ConcurrentPausingMachine>(
                    "unpaused",
                    [](const ConcurrentPausingMachine& m) {
                        m.unpaused_runs->fetch_add(1,
                                                   std::memory_order_relaxed);
                    }),
            };
        }
    };

    struct ConcurrentPausingBreakOnceMachine
        : hs::ConcurrentStateMachine<ConcurrentPausingBreakOnceMachine> {
        std::atomic<bool> broken{false};

        std::vector<hs::ConcurrentRule<ConcurrentPausingBreakOnceMachine>>
        rules() {
            return {hs::ConcurrentRule<ConcurrentPausingBreakOnceMachine>(
                "break_it",
                [](hegel::TestCase&, ConcurrentPausingBreakOnceMachine& m) {
                    m.broken.store(true, std::memory_order_relaxed);
                })};
        }

        std::vector<hs::Invariant<ConcurrentPausingBreakOnceMachine>>
        invariants() const {
            return {hs::Invariant<ConcurrentPausingBreakOnceMachine>(
                {.name = "not_broken",
                 .pause_faults = true,
                 .invariant = [](const ConcurrentPausingBreakOnceMachine& m) {
                     if (m.broken.load(std::memory_order_relaxed)) {
                         throw std::runtime_error("machine is broken");
                     }
                 }})};
        }
    };

    struct Boom : hs::ConcurrentStateMachine<Boom> {
        std::vector<hs::ConcurrentRule<Boom>> rules() {
            return {hs::ConcurrentRule<Boom>(
                "boom", [](hegel::TestCase& tc, Boom&) {
                    int value = tc.draw(hegel::generators::integers<int>());
                    throw std::runtime_error("concurrent boom " +
                                             std::to_string(value));
                })};
        }
    };

    // Fails on its first rule call and once more on the first rule call
    // from its thirtieth case on (swarm testing may leave a case without
    // any): by then the engine has finished replaying the first failure and
    // is generating again, so the second failure is found by a generation
    // case.
    struct BoomTwice : hs::ConcurrentStateMachine<BoomTwice> {
        static inline std::atomic<int> cases{0};
        static inline std::atomic<bool> first_fired{false};
        static inline std::atomic<bool> second_fired{false};
        int index = ++cases;
        std::vector<hs::ConcurrentRule<BoomTwice>> rules() {
            return {hs::ConcurrentRule<BoomTwice>(
                "boom twice", [](hegel::TestCase& tc, BoomTwice& machine) {
                    int value = tc.draw(hegel::generators::integers<int>());
                    tc.note("value " + std::to_string(value));
                    if (!first_fired.exchange(true)) {
                        throw std::runtime_error("first call fails");
                    }
                    if (machine.index >= 30 && !second_fired.exchange(true)) {
                        throw std::logic_error("thirtieth case fails");
                    }
                })};
        }
    };

    struct RejectsEveryRule : hs::ConcurrentStateMachine<RejectsEveryRule> {
        std::vector<hs::ConcurrentRule<RejectsEveryRule>> rules() {
            return {hs::ConcurrentRule<RejectsEveryRule>(
                "reject", [](hegel::TestCase& tc, RejectsEveryRule&) {
                    tc.assume(false);
                })};
        }
    };

    struct ThrowsInvalidArgument
        : hs::ConcurrentStateMachine<ThrowsInvalidArgument> {
        std::vector<hs::ConcurrentRule<ThrowsInvalidArgument>> rules() {
            return {hs::ConcurrentRule<ThrowsInvalidArgument>(
                "throw", [](hegel::TestCase&, ThrowsInvalidArgument&) {
                    throw std::invalid_argument("invalid rule");
                })};
        }
    };

    struct ThrowsNonStandard : hs::ConcurrentStateMachine<ThrowsNonStandard> {
        std::vector<hs::ConcurrentRule<ThrowsNonStandard>> rules() {
            return {hs::ConcurrentRule<ThrowsNonStandard>(
                "throw",
                [](hegel::TestCase&, ThrowsNonStandard&) { throw 42; })};
        }
    };

    struct NoRules : hs::ConcurrentStateMachine<NoRules> {
        std::vector<hs::ConcurrentRule<NoRules>> rules() { return {}; }
    };

    struct LoopingWorker : hs::ConcurrentStateMachine<LoopingWorker> {
        explicit LoopingWorker(std::atomic<int>* repetitions)
            : repetitions(repetitions) {}
        std::atomic<int>* repetitions;
        std::vector<hs::ConcurrentRule<LoopingWorker>> rules() {
            return {hs::ConcurrentRule<LoopingWorker>(
                "loop", [](hegel::TestCase& tc, LoopingWorker& m) {
                    tc.repeat([&] {
                        (void)tc.draw(gs::booleans());
                        m.repetitions->fetch_add(1, std::memory_order_relaxed);
                    });
                })};
        }
    };

    struct Rounds : hs::ConcurrentStateMachine<Rounds> {
        std::vector<hs::ConcurrentRule<Rounds>> rules() {
            return {
                hs::ConcurrentRule<Rounds>("write", {"write"},
                                           [](hegel::TestCase&, Rounds&) {}),
                hs::ConcurrentRule<Rounds>("flush", {"flush"},
                                           [](hegel::TestCase&, Rounds&) {}),
                hs::ConcurrentRule<Rounds>("read", {"write", "flush"},
                                           [](hegel::TestCase&, Rounds&) {}),
            };
        }
    };

    struct NoGroups : hs::ConcurrentStateMachine<NoGroups> {
        std::vector<hs::ConcurrentRule<NoGroups>> rules() {
            return {hs::ConcurrentRule<NoGroups>(
                "homeless", {}, [](hegel::TestCase&, NoGroups&) {})};
        }
    };

    struct RepeatedGroup : hs::ConcurrentStateMachine<RepeatedGroup> {
        std::vector<hs::ConcurrentRule<RepeatedGroup>> rules() {
            return {hs::ConcurrentRule<RepeatedGroup>(
                "twice", {"g", "g"}, [](hegel::TestCase&, RepeatedGroup&) {})};
        }
    };
} // namespace

// A worker whose repeat() loop the engine ends ends the test case, as
// passing: the code after run_concurrent() never runs.
TEST(ConcurrentStateful, LoopEndingInAWorkerEndsTheCase) {
    std::atomic<int> repetitions{0};
    int returned_after_looping = 0;
    hegel::test(
        [&](hegel::TestCase& tc) {
            int before = repetitions.load();
            LoopingWorker machine(&repetitions);
            hs::run_concurrent(machine, tc, 1, 1);
            if (repetitions.load() > before) {
                returned_after_looping++;
            }
        },
        hegel::Settings{.test_cases = 20,
                        .database = hegel::Database::disabled()});
    EXPECT_EQ(returned_after_looping, 0);
    EXPECT_GT(repetitions.load(), 0);
}

TEST(ConcurrentStateful, FixedSingleWorkerPasses) {
    hegel::test(
        [](hegel::TestCase& tc) {
            ConcurrentCounter machine;
            hs::run_concurrent(machine, tc, 1, 1, {.step_count = 5});
        },
        hegel::Settings{.test_cases = 5,
                        .database = hegel::Database::disabled()});
}

TEST(ConcurrentStateful, StepCountBelowOneThrows) {
    EXPECT_THROW(hegel::test(
                     [](hegel::TestCase& tc) {
                         ConcurrentCounter machine;
                         hs::run_concurrent(machine, tc, 1, 1,
                                            {.step_count = 0});
                     },
                     hegel::Settings{.database = hegel::Database::disabled()}),
                 std::invalid_argument);
}

TEST(ConcurrentStateful, GroupedMachinePasses) {
    hegel::test(
        [](hegel::TestCase& tc) {
            Grouped machine;
            hs::run_concurrent(machine, tc, 1, 3, {.step_count = 10});
        },
        hegel::Settings{.test_cases = 10,
                        .database = hegel::Database::disabled()});
}

TEST(ConcurrentStateful, RuleGroupsAreTheGroupsGiven) {
    Rounds rounds;
    std::vector<hs::ConcurrentRule<Rounds>> rules = rounds.rules();
    ASSERT_EQ(rules.size(), 3);
    EXPECT_EQ(rules[0].groups(), std::vector<std::string>{"write"});
    EXPECT_EQ(rules[1].groups(), std::vector<std::string>{"flush"});
    EXPECT_EQ(rules[2].groups(), (std::vector<std::string>{"write", "flush"}));

    Grouped grouped;
    EXPECT_EQ(grouped.rules().back().groups(),
              std::vector<std::string>{hs::anonymous_group});
}

TEST(ConcurrentStateful, RuleInSeveralGroupsRunsInTheRoundsOfEach) {
    testing::internal::CaptureStderr();
    hegel::test(
        [](hegel::TestCase& tc) {
            Rounds machine;
            hs::run_concurrent(machine, tc, 2, 2, {.step_count = 40});
        },
        hegel::Settings{.test_cases = 20,
                        .verbosity = hegel::Verbosity::Verbose,
                        .database = hegel::Database::disabled()});
    std::string output = testing::internal::GetCapturedStderr();

    std::string current_group;
    std::set<std::string> read_under;
    std::istringstream lines(output);
    std::string line;
    while (std::getline(lines, line)) {
        std::size_t round = line.find(": group \"");
        if (line.find("Round ") != std::string::npos &&
            round != std::string::npos) {
            std::size_t start = round + std::string(": group \"").size();
            current_group = line.substr(start, line.find('"', start) - start);
        } else if (line.find("Rule: read") != std::string::npos) {
            read_under.insert(current_group);
        } else if (line.find("Rule: write") != std::string::npos) {
            EXPECT_EQ(current_group, "write") << line;
        } else if (line.find("Rule: flush") != std::string::npos) {
            EXPECT_EQ(current_group, "flush") << line;
        }
    }
    EXPECT_EQ(read_under, (std::set<std::string>{"write", "flush"})) << output;
}

TEST(ConcurrentStateful, RuleWithoutGroupsIsRejectedByTheEngine) {
    std::string message;
    EXPECT_THROW(
        try {
            hegel::test(
                [](hegel::TestCase& tc) {
                    NoGroups machine;
                    hs::run_concurrent(machine, tc, 1, 1);
                },
                hegel::Settings{.verbosity = hegel::Verbosity::Quiet,
                                .database = hegel::Database::disabled()});
        } catch (const std::invalid_argument& error) {
            message = error.what();
            throw;
        },
        std::invalid_argument);
    EXPECT_NE(message.find("a rule must belong to at least one group, but "
                           "rule 0 (homeless) has none"),
              std::string::npos)
        << message;
}

TEST(ConcurrentStateful, RuleRepeatingAGroupIsRejectedByTheEngine) {
    std::string message;
    EXPECT_THROW(
        try {
            hegel::test(
                [](hegel::TestCase& tc) {
                    RepeatedGroup machine;
                    hs::run_concurrent(machine, tc, 1, 1);
                },
                hegel::Settings{.verbosity = hegel::Verbosity::Quiet,
                                .database = hegel::Database::disabled()});
        } catch (const std::invalid_argument& error) {
            message = error.what();
            throw;
        },
        std::invalid_argument);
    EXPECT_NE(message.find("a rule's groups must be distinct, but rule 0 "
                           "(twice) lists group 0 twice"),
              std::string::npos)
        << message;
}

TEST(ConcurrentStateful, InvariantsAreSampledRatherThanRunAfterEveryRound) {
    auto rules_run = std::make_shared<std::atomic<int64_t>>(0);
    auto invariants_run = std::make_shared<std::atomic<int64_t>>(0);
    hegel::test(
        [rules_run, invariants_run](hegel::TestCase& tc) {
            ConcurrentSampledInvariantMachine machine(rules_run,
                                                      invariants_run);
            hs::run_concurrent(machine, tc, 1, 1);
        },
        hegel::Settings{.test_cases = 20,
                        .database = hegel::Database::disabled()});

    int64_t rule_count = rules_run->load(std::memory_order_relaxed);
    int64_t invariant_count = invariants_run->load(std::memory_order_relaxed);
    EXPECT_GE(invariant_count, 2);
    EXPECT_LT(invariant_count, rule_count / 4)
        << "expected sampled invariant runs (" << invariant_count
        << ") to stay far below rule runs (" << rule_count << ")";
}

TEST(ConcurrentStateful, PausingInvariantsRunLikeOtherInvariants) {
    auto paused_runs = std::make_shared<std::atomic<int64_t>>(0);
    auto unpaused_runs = std::make_shared<std::atomic<int64_t>>(0);
    hegel::test(
        [paused_runs, unpaused_runs](hegel::TestCase& tc) {
            ConcurrentPausingMachine machine(paused_runs, unpaused_runs);
            hs::run_concurrent(machine, tc, 1, 3, {.step_count = 20});
        },
        hegel::Settings{.test_cases = 20,
                        .database = hegel::Database::disabled()});

    EXPECT_GE(paused_runs->load(std::memory_order_relaxed), 2);
    EXPECT_GE(unpaused_runs->load(std::memory_order_relaxed), 2);
}

TEST(ConcurrentStateful, ThrowingPausingInvariantIsReported) {
    testing::internal::CaptureStderr();
    std::string message;
    EXPECT_THROW(
        try {
            hegel::test(
                [](hegel::TestCase& tc) {
                    ConcurrentPausingBreakOnceMachine machine;
                    hs::run_concurrent(machine, tc, 1, 3);
                },
                hegel::Settings{.database = hegel::Database::disabled()});
        } catch (const std::runtime_error& error) {
            message = error.what();
            throw;
        },
        std::runtime_error);
    std::string output = testing::internal::GetCapturedStderr();
    EXPECT_NE(output.find("Invariant not_broken failed:\n"), std::string::npos)
        << output;
    EXPECT_NE(message.find("machine is broken"), std::string::npos) << message;
}

TEST(ConcurrentPools, AddReuseAndConsume) {
    hegel::test([](hegel::TestCase& tc) {
        hs::ConcurrentPool<int64_t> pool(tc);
        EXPECT_TRUE(pool.empty());
        pool.add(tc, 10);
        pool.add(tc, 20);
        EXPECT_EQ(pool.size(), 2);
        int64_t reused = tc.draw(hs::values_reusable(pool));
        EXPECT_TRUE(reused == 10 || reused == 20);
        EXPECT_EQ(pool.size(), 2);
        int64_t first = tc.draw(hs::values_consumed(pool));
        EXPECT_EQ(pool.size(), 1);
        int64_t second = tc.draw(hs::values_consumed(pool));
        EXPECT_EQ(first + second, 30);
        EXPECT_TRUE(pool.empty());
    });
}

TEST(ConcurrentPools, FilteredConsumeRestoresRejectedValues) {
    hegel::test(
        [](hegel::TestCase& tc) {
            hs::ConcurrentPool<int> pool(tc);
            pool.add(tc, 1);
            pool.add(tc, 2);
            pool.add(tc, 3);
            int even = tc.draw(hs::values_consumed(pool).filter(
                [](const int& x) { return x % 2 == 0; }));
            EXPECT_EQ(even, 2);
            EXPECT_EQ(pool.size(), 2u);
            int a = tc.draw(hs::values_consumed(pool));
            int b = tc.draw(hs::values_consumed(pool));
            EXPECT_EQ(a + b, 4);
            pool.add(tc, 4);
            int reused = tc.draw(hs::values_reusable(pool).filter(
                [](const int& x) { return x == 4; }));
            EXPECT_EQ(reused, 4);
        },
        hegel::Settings{.test_cases = 100,
                        .database = hegel::Database::disabled()});
}

TEST(ConcurrentPools, SharedAcrossWorkers) {
    hegel::test(
        [](hegel::TestCase& tc) {
            PoolMachine machine(tc);
            hs::run_concurrent(machine, tc, 1, 3, {.step_count = 10});
        },
        hegel::Settings{.test_cases = 10,
                        .database = hegel::Database::disabled()});
}

TEST(ConcurrentStateful, WorkerExceptionHasOriginAndBufferedOutput) {
    testing::internal::CaptureStderr();
    std::string message;
    try {
        hegel::test(
            [](hegel::TestCase& tc) {
                Boom machine;
                hs::run_concurrent(machine, tc, 2, 2);
            },
            hegel::Settings{.print_blob = true,
                            .database = hegel::Database::disabled()});
    } catch (const std::runtime_error& error) {
        message = error.what();
    }
    std::string output = testing::internal::GetCapturedStderr();

    EXPECT_NE(message.find("concurrent boom"), std::string::npos) << message;
    EXPECT_NE(output.find("---------------- Round 1: group \"<anonymous>\" "
                          "----------------"),
              std::string::npos)
        << output;

    std::smatch rule_match;
    std::regex rule_pattern(
        R"(\[worker ([0-9]+) \+[0-9]+\.[0-9]{3}ms\] +Rule: boom \{)");
    ASSERT_TRUE(std::regex_search(output, rule_match, rule_pattern)) << output;
    std::string worker = rule_match[1].str();
    std::regex draw_pattern("\\[worker " + worker +
                            " \\+[0-9]+\\.[0-9]{3}ms\\] +auto "
                            "draw_[0-9]+ =");
    EXPECT_TRUE(std::regex_search(output, draw_pattern)) << output;
    std::regex failed_pattern(
        "\\[worker " + worker + " \\+[0-9]+\\.[0-9]{3}ms\\] +\\}\n\\[worker " +
        worker + " \\+[0-9]+\\.[0-9]{3}ms\\] +Rule boom failed:");
    EXPECT_TRUE(std::regex_search(output, failed_pattern)) << output;
    EXPECT_EQ(output.find("<unknown>"), std::string::npos) << output;
    EXPECT_NE(output.find("To reproduce this failure"), std::string::npos)
        << output;
}

// Failures that never replay are reported unconfirmed, without a reproduce
// blob; one found after the run switched to nondeterministic handling is
// reported from the worker output the engine had the run capture.
TEST(ConcurrentStateful, UnconfirmedFailuresAreReportedFromCapturedOutput) {
    BoomTwice::cases = 0;
    BoomTwice::first_fired = false;
    BoomTwice::second_fired = false;
    testing::internal::CaptureStderr();
    std::string message;
    try {
        hegel::test(
            [](hegel::TestCase& tc) {
                BoomTwice machine;
                hs::run_concurrent(machine, tc, 2, 2);
            },
            hegel::Settings{.test_cases = 60,
                            .report_multiple_failures = true,
                            .stop_on_first_failure = false,
                            .database = hegel::Database::disabled(),
                            .suppress_health_check =
                                hegel::all_health_checks()});
    } catch (const std::exception& error) {
        message = error.what();
    }
    std::string output = testing::internal::GetCapturedStderr();

    EXPECT_NE(message.find("2 distinct failures"), std::string::npos)
        << message;
    EXPECT_NE(output.find("note: unconfirmed failure"), std::string::npos)
        << output;
    EXPECT_NE(message.find("first call fails"), std::string::npos) << message;
    EXPECT_NE(message.find("thirtieth case fails"), std::string::npos)
        << message;
    EXPECT_NE(output.find("---------------- Round 1: group \"<anonymous>\" "
                          "----------------"),
              std::string::npos)
        << output;
    std::regex rule_pattern(
        R"(\[worker [0-9]+ \+[0-9]+\.[0-9]{3}ms\] +Rule: boom twice)");
    EXPECT_TRUE(std::regex_search(output, rule_pattern)) << output;
    EXPECT_EQ(output.find("To reproduce"), std::string::npos) << output;
}

TEST(ConcurrentStateful, FixedSingleWorkerFailureRemainsDeterministic) {
    testing::internal::CaptureStderr();
    EXPECT_THROW(hegel::test(
                     [](hegel::TestCase& tc) {
                         Boom machine;
                         hs::run_concurrent(machine, tc, 1, 1);
                     },
                     hegel::Settings{.print_blob = true,
                                     .database = hegel::Database::disabled()}),
                 std::runtime_error);
    std::string output = testing::internal::GetCapturedStderr();
    Approvals::verify(output, scrub_concurrent_report());
}

TEST(ConcurrentStateful, FailureReportNotesTheRoundsConcurrencyLevel) {
    testing::internal::CaptureStderr();
    EXPECT_THROW(hegel::test(
                     [](hegel::TestCase& tc) {
                         Boom machine;
                         hs::run_concurrent(machine, tc, 1, 3);
                     },
                     hegel::Settings{.database = hegel::Database::disabled()}),
                 std::runtime_error);
    std::string output = testing::internal::GetCapturedStderr();
    EXPECT_NE(output.find("Concurrency level: 1"), std::string::npos) << output;
    EXPECT_EQ(output.find("Concurrency level: 3"), std::string::npos) << output;
}

TEST(ConcurrentStateful, AllRejectedRulesAreDiscarded) {
    hegel::test(
        [](hegel::TestCase& tc) {
            RejectsEveryRule machine;
            hs::run_concurrent(machine, tc, 1, 1);
        },
        hegel::Settings{.test_cases = 1,
                        .verbosity = hegel::Verbosity::Quiet,
                        .database = hegel::Database::disabled()});
}

TEST(ConcurrentStateful, InvalidArgumentFromWorkerIsRethrown) {
    EXPECT_THROW(hegel::test(
                     [](hegel::TestCase& tc) {
                         ThrowsInvalidArgument machine;
                         hs::run_concurrent(machine, tc, 1, 1);
                     },
                     hegel::Settings{.verbosity = hegel::Verbosity::Quiet,
                                     .database = hegel::Database::disabled()}),
                 std::invalid_argument);
}

TEST(ConcurrentStateful, NonStandardExceptionFromWorkerIsRethrown) {
    EXPECT_ANY_THROW(hegel::test(
        [](hegel::TestCase& tc) {
            ThrowsNonStandard machine;
            hs::run_concurrent(machine, tc, 1, 1);
        },
        hegel::Settings{.verbosity = hegel::Verbosity::Quiet,
                        .database = hegel::Database::disabled()}));
}

TEST(ConcurrentStateful, InvalidConcurrencyBoundsAreRejected) {
    for (const auto& [minimum, maximum] :
         std::vector<std::pair<int64_t, int64_t>>{{0, 1}, {2, 1}}) {
        EXPECT_THROW(
            hegel::test(
                [=](hegel::TestCase& tc) {
                    ConcurrentCounter machine;
                    hs::run_concurrent(machine, tc, minimum, maximum);
                },
                hegel::Settings{.database = hegel::Database::disabled()}),
            std::invalid_argument);
    }
}

TEST(ConcurrentStateful, MachineWithoutRulesIsRejected) {
    EXPECT_THROW(hegel::test(
                     [](hegel::TestCase& tc) {
                         NoRules machine;
                         hs::run_concurrent(machine, tc, 1, 1);
                     },
                     hegel::Settings{.database = hegel::Database::disabled()}),
                 std::invalid_argument);
}

namespace {
    struct RuleCounts {
        std::atomic<int> heavy{0};
        std::atomic<int> light{0};
    };

    struct Weighted : hs::StateMachine<Weighted, int> {
        RuleCounts& counts;
        double weight;

        Weighted(RuleCounts& c, double w)
            : StateMachine({.initial_state = 0}), counts(c), weight(w) {}

        std::vector<hs::Rule<Weighted>> rules() {
            return {
                hs::Rule<Weighted>(
                    {.name = "heavy",
                     .weight = weight,
                     .step = [](hegel::TestCase&,
                                Weighted& m) { m.counts.heavy++; }}),
                hs::Rule<Weighted>(
                    "light",
                    [](hegel::TestCase&, Weighted& m) { m.counts.light++; }),
            };
        }
    };

    struct ConcurrentWeighted : hs::ConcurrentStateMachine<ConcurrentWeighted> {
        RuleCounts& counts;
        double weight;

        ConcurrentWeighted(RuleCounts& c, double w) : counts(c), weight(w) {}

        std::vector<hs::ConcurrentRule<ConcurrentWeighted>> rules() {
            return {
                hs::ConcurrentRule<ConcurrentWeighted>(
                    {.name = "heavy",
                     .groups = {"only"},
                     .weight = weight,
                     .step = [](hegel::TestCase&,
                                ConcurrentWeighted& m) { m.counts.heavy++; }}),
                hs::ConcurrentRule<ConcurrentWeighted>(
                    "light", {"only"},
                    [](hegel::TestCase&, ConcurrentWeighted& m) {
                        m.counts.light++;
                    }),
            };
        }
    };

    hegel::Settings weight_settings() {
        return hegel::Settings{.test_cases = 50,
                               .verbosity = hegel::Verbosity::Quiet,
                               .derandomize = true,
                               .database = hegel::Database::disabled()};
    }

    bool dominated(const RuleCounts& counts) {
        return counts.light.load() > 0 &&
               counts.heavy.load() >= 10 * counts.light.load();
    }
} // namespace

TEST(StatefulWeights, PositionalArgumentsSetTheWeightAndFlag) {
    auto step = [](hegel::TestCase&, Weighted&) {};
    EXPECT_EQ(hs::Rule<Weighted>("rule", 2.5, step).weight(), 2.5);
    EXPECT_EQ(
        hs::ConcurrentRule<Weighted>("rule", {"only"}, 2.5, step).weight(),
        2.5);
    EXPECT_TRUE(hs::Invariant<Weighted>("check", true, [](const Weighted&) {
                }).always_check());
}

TEST(StatefulWeights, HeavierRuleRunsMoreOften) {
    bool heavy_dominated = false;
    hegel::test(
        [&](hegel::TestCase& tc) {
            RuleCounts counts;
            Weighted machine(counts, 50.0);
            hs::run(machine, tc);
            heavy_dominated |= dominated(counts);
        },
        weight_settings());
    EXPECT_TRUE(heavy_dominated);
}

TEST(StatefulWeights, HeavierConcurrentRuleRunsMoreOften) {
    bool heavy_dominated = false;
    hegel::test(
        [&](hegel::TestCase& tc) {
            RuleCounts counts;
            ConcurrentWeighted machine(counts, 50.0);
            hs::run_concurrent(machine, tc, 1, 1);
            heavy_dominated |= dominated(counts);
        },
        weight_settings());
    EXPECT_TRUE(heavy_dominated);
}

TEST(StatefulWeights, InvalidWeightIsRejectedByTheEngine) {
    std::string message;
    RuleCounts counts;
    try {
        hegel::test(
            [&](hegel::TestCase& tc) {
                Weighted machine(counts, 0.0);
                hs::run(machine, tc);
            },
            weight_settings());
    } catch (const std::invalid_argument& error) {
        message = error.what();
    }
    EXPECT_NE(message.find("rule weights must be finite and positive"),
              std::string::npos)
        << message;
}

namespace {
    struct CheckCounts {
        std::atomic<int64_t> rules{0};
        std::atomic<int64_t> checks{0};
    };

    struct AlwaysChecked : hs::StateMachine<AlwaysChecked, int> {
        CheckCounts& counts;

        explicit AlwaysChecked(CheckCounts& c)
            : StateMachine({.initial_state = 0}), counts(c) {}

        std::vector<hs::Rule<AlwaysChecked>> rules() {
            return {hs::Rule<AlwaysChecked>(
                "rule",
                [](hegel::TestCase&, AlwaysChecked& m) { m.counts.rules++; })};
        }

        std::vector<hs::Invariant<AlwaysChecked>> invariants() const {
            return {hs::Invariant<AlwaysChecked>(
                {.name = "check",
                 .always_check = true,
                 .invariant = [](const AlwaysChecked& m) {
                     m.counts.checks++;
                 }})};
        }
    };

    struct ConcurrentAlwaysChecked
        : hs::ConcurrentStateMachine<ConcurrentAlwaysChecked> {
        CheckCounts& counts;

        explicit ConcurrentAlwaysChecked(CheckCounts& c) : counts(c) {}

        std::vector<hs::ConcurrentRule<ConcurrentAlwaysChecked>> rules() {
            return {{"rule", [](hegel::TestCase&, ConcurrentAlwaysChecked& m) {
                         m.counts.rules++;
                     }}};
        }

        std::vector<hs::Invariant<ConcurrentAlwaysChecked>> invariants() const {
            return {hs::Invariant<ConcurrentAlwaysChecked>(
                {.name = "check",
                 .always_check = true,
                 .invariant = [](const ConcurrentAlwaysChecked& m) {
                     m.counts.checks++;
                 }})};
        }
    };
} // namespace

TEST(StatefulInvariants, AlwaysCheckedInvariantRunsAfterEveryStep) {
    CheckCounts counts;
    hegel::test(
        [&](hegel::TestCase& tc) {
            AlwaysChecked machine(counts);
            hs::run(machine, tc);
        },
        hegel::Settings{.test_cases = 20,
                        .database = hegel::Database::disabled()});
    EXPECT_GE(counts.checks.load(), counts.rules.load());
}

TEST(StatefulInvariants, AlwaysCheckedInvariantRunsAfterEveryRound) {
    CheckCounts counts;
    hegel::test(
        [&](hegel::TestCase& tc) {
            ConcurrentAlwaysChecked machine(counts);
            hs::run_concurrent(machine, tc, 1, 1);
        },
        hegel::Settings{.test_cases = 20,
                        .database = hegel::Database::disabled()});
    EXPECT_GE(counts.checks.load(), counts.rules.load() / 4);
}

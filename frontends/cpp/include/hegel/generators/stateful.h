#pragma once

#include <condition_variable>
#include <cstddef>
#include <cstdint>
#include <exception>
#include <functional>
#include <map>
#include <memory>
#include <mutex>
#include <optional>
#include <stdexcept>
#include <string>
#include <thread>
#include <type_traits>
#include <utility>
#include <vector>

#include "hegel/antithesis.h"
#include "hegel/core.h"

/**
 * @brief Stateful (model-based) property testing.
 *
 * A stateful test exercises a system through a sequence of randomly chosen
 * actions ("rules") applied to a state machine. Derive a machine from
 * @ref StateMachine and define its @c rules(). Each @ref Rule is a name and a
 * step function that performs one application of the rule, drawing any
 * arguments it needs from the test case and mutating the machine. Invariants
 * are predicates on the machine evaluated in full before any step and after
 * the final step, and sampled at intermediate join points. An invariant must
 * throw when violated.
 *
 * To run a state machine, pass an instance to @ref run inside a
 * @ref hegel::test. Examples in this documentation assume the alias
 * `namespace gs = hegel::generators;`.
 *
 * Example: an integer stack.
 *
 * @code{.cpp}
    struct IntegerStack
        : hegel::stateful::StateMachine<IntegerStack, std::vector<int>> {
        IntegerStack() : StateMachine({.initial_state = {}}) {}

        std::vector<hegel::stateful::Rule<IntegerStack>> rules() {
            return {
                hegel::stateful::Rule<IntegerStack>(
                    "push", [](hegel::TestCase& tc, IntegerStack& m) {
                        m.state.push_back(tc.draw(gs::integers<int>(
                            {.min_value = 0, .max_value = 100})));
                    }),
                hegel::stateful::Rule<IntegerStack>(
                    "pop", [](hegel::TestCase& tc, IntegerStack& m) {
                        tc.assume(!m.state.empty());
                        m.state.pop_back();
                    }),
            };
        }
    };

    HEGEL_TEST(stack_operations)(hegel::TestCase& tc) {
        IntegerStack machine;
        hegel::stateful::run(machine, tc);
    }
 * @endcode
 */
namespace hegel::stateful {

    using hegel::generators::Generator;
    using hegel::generators::IGenerator;

    template <typename T> class VariablesGenerator;
    template <typename T> class Invariant;

    /// The group name for rules that do not specify a group.
    inline constexpr const char* anonymous_group = "<anonymous>";

    /**
     * @brief Arguments for the @ref ConcurrentRule constructor.
     *
     * @code{.cpp}
        hegel::stateful::ConcurrentRule<Bank>(
            {.name = "transfer",
             .groups = {"bank"},
             .weight = 6.0,
             .step = [](hegel::TestCase& tc, Bank& bank) { ... }});
     * @endcode
     *
     * @tparam M The state-machine type that the rule acts on
     */
    template <typename M> struct ConcurrentRuleParams {
        /// The name of the rule.
        std::string name;
        /// The concurrency groups of the rule.
        std::vector<std::string> groups = {anonymous_group};
        /// A hint for how often to choose the rule, relative to the other
        /// rules of the current group. The engine rejects a weight that is not
        /// finite and positive.
        double weight = 1.0;
        /// The function the rule applies.
        std::function<void(TestCase&, M&)> step;
    };

    /**
     * @brief An action that a worker can apply to a concurrent state machine.
     *
     * A rule belongs to one or more concurrency groups. Rules that share a
     * group can run concurrently in the rounds of that group. Rules that
     * share no group never overlap. A rule that belongs to several groups
     * runs in the rounds of each of them. A rule that does not specify a
     * group uses @ref anonymous_group.
     *
     * The engine rejects a rule with an empty group list or a repeated group
     * when the machine starts, with @c std::invalid_argument.
     *
     * @tparam M The state-machine type that the rule acts on
     */
    template <typename M> class ConcurrentRule {
      public:
        /// The function the rule applies.
        using Step = std::function<void(TestCase&, M&)>;

        /**
         * @brief Creates a rule in @ref anonymous_group.
         *
         * @param name The name of the rule
         * @param step The function the rule applies.
         */
        ConcurrentRule(std::string name, Step step)
            : ConcurrentRule(std::move(name),
                             std::vector<std::string>{anonymous_group},
                             std::move(step)) {}

        /**
         * @brief Creates a rule in the specified groups.
         *
         * @param name The name of the rule
         * @param groups The concurrency groups of the rule
         * @param step The function the rule applies
         */
        ConcurrentRule(std::string name, std::vector<std::string> groups,
                       Step step)
            : ConcurrentRule(std::move(name), std::move(groups), 1.0,
                             std::move(step)) {}

        /**
         * @brief Creates a rule in the specified groups with a weight.
         *
         * @param name The name of the rule
         * @param groups The concurrency groups of the rule
         * @param weight The selection weight of the rule
         * @param step The function the rule applies
         */
        ConcurrentRule(std::string name, std::vector<std::string> groups,
                       double weight, Step step)
            : ConcurrentRule(ConcurrentRuleParams<M>{std::move(name),
                                                     std::move(groups), weight,
                                                     std::move(step)}) {}

        /**
         * @brief Creates a rule from named arguments.
         *
         * @param params The name, groups, weight and step of the rule
         */
        explicit ConcurrentRule(ConcurrentRuleParams<M> params)
            : name_(std::move(params.name)), groups_(std::move(params.groups)),
              weight_(params.weight), step_(std::move(params.step)) {}

        /**
         * @brief Returns the name of the rule.
         *
         * @return The name of the rule
         */
        const std::string& name() const { return name_; }

        /**
         * @brief Returns the concurrency groups of the rule.
         *
         * @return The concurrency groups of the rule
         */
        const std::vector<std::string>& groups() const { return groups_; }

        /**
         * @brief Returns the weight of the rule.
         *
         * @return The weight of the rule
         */
        double weight() const { return weight_; }

        /**
         * @brief Returns the function the rule applies.
         *
         * @return The function the rule applies
         */
        const Step& step() const { return step_; }

      private:
        std::string name_;
        std::vector<std::string> groups_;
        double weight_;
        Step step_;
    };

    /**
     * @brief Base class for a concurrent state machine.
     *
     * Derive a machine from this class. Define a @c rules() member that returns
     * the rules for the machine. Override @ref invariants to add invariant
     * checks.
     *
     * This example tests a key-value store that has a lost-update bug. The
     * @c increment operation reads a value and then writes the incremented
     * value in a separate operation. Thus, two workers can overwrite an
     * update. The invariant compares the stored total with the number of
     * completed increments.
     *
     * Each rule lists the concurrency groups it belongs to. The
     * @c operations group contains the register, increment, and read rules,
     * which can run concurrently. The @c snapshot group contains the snapshot
     * and read rules, so a snapshot never overlaps with a register or an
     * increment, but a read can overlap with either: the read rule is in both
     * groups and runs in the rounds of each of them.
     *
     * @code{.cpp}
        class ConcurrentKVStore {
          public:
            std::optional<int64_t> get(int key) const {
                std::lock_guard<std::mutex> lock(mutex_);
                auto value = values_.find(key);
                if (value == values_.end()) {
                    return std::nullopt;
                }
                return value->second;
            }

            void put(int key, int64_t value) {
                std::lock_guard<std::mutex> lock(mutex_);
                values_[key] = value;
            }

            bool put_if_absent(int key, int64_t value) {
                std::lock_guard<std::mutex> lock(mutex_);
                return values_.emplace(key, value).second;
            }

            void increment(int key) {
                int64_t value = get(key).value_or(0);
                std::this_thread::yield();
                put(key, value + 1);
            }

            std::map<int, int64_t> snapshot() const {
                std::lock_guard<std::mutex> lock(mutex_);
                return values_;
            }

          private:
            mutable std::mutex mutex_;
            std::map<int, int64_t> values_;
        };

        struct ConcurrentKV
            : hegel::stateful::ConcurrentStateMachine<ConcurrentKV> {
            ConcurrentKVStore store;
            hegel::stateful::ConcurrentPool<int> keys;
            std::atomic<int64_t> increments{0};

            explicit ConcurrentKV(hegel::TestCase& tc) : keys(tc) {}

            std::vector<hegel::stateful::ConcurrentRule<ConcurrentKV>>
            rules() {
                return {
                    {"register", {"operations"},
                     [](hegel::TestCase& tc, ConcurrentKV& m) {
                         int key = tc.draw(hegel::generators::integers<int>(
                             {.min_value = 0, .max_value = 3}));
                         if (m.store.put_if_absent(key, 0)) {
                             m.keys.add(tc, key);
                         }
                     }},
                    {"increment", {"operations"},
                     [](hegel::TestCase& tc, ConcurrentKV& m) {
                         int key = tc.draw(
                             hegel::stateful::values_reusable(m.keys));
                         m.store.increment(key);
                         m.increments.fetch_add(1);
                     }},
                    {"read", {"operations", "snapshot"},
                     [](hegel::TestCase& tc, ConcurrentKV& m) {
                         int key = tc.draw(
                             hegel::stateful::values_reusable(m.keys));
                         int64_t value = m.store.get(key).value_or(0);
                         tc.note("read " + std::to_string(key) + " -> " +
                                 std::to_string(value));
                     }},
                    {"snapshot", {"snapshot"},
                     [](hegel::TestCase& tc, ConcurrentKV& m) {
                         tc.note("snapshot holds " +
                                 std::to_string(m.store.snapshot().size()) +
                                 " keys");
                     }},
                };
            }

            std::vector<hegel::stateful::Invariant<ConcurrentKV>> invariants()
                const {
                return {{"no_lost_updates", [](const ConcurrentKV& m) {
                             int64_t stored = 0;
                             for (const auto& entry : m.store.snapshot()) {
                                 stored += entry.second;
                             }
                             int64_t performed = m.increments.load();
                             if (stored != performed) {
                                 throw std::runtime_error(
                                     "the store lost an increment");
                             }
                         }}};
            }
        };

        HEGEL_TEST(concurrent_kv)(hegel::TestCase& tc) {
            ConcurrentKV machine(tc);
            hegel::stateful::run_concurrent(machine, tc, 1, 4);
        }
     * @endcode
     *
     * @tparam Derived The deriving state-machine type
     */
    template <typename Derived> class ConcurrentStateMachine {
      public:
        /**
         * @brief Returns the invariants of the machine.
         *
         * Override this member to add invariants. There are no invariants by
         * default.
         *
         * @return The invariants of the machine
         */
        std::vector<Invariant<Derived>> invariants() const { return {}; }
    };

    /**
     * @brief A pool of previously generated values.  A pool lets data flow from
     * one rule to another, so a rule can act on a handle or identifier that an
     * earlier rule produced rather than on a freshly drawn value.
     *
     * Create one with its constructor and populate it with @ref add. To draw
     * from the pool, use the generators @ref values_reusable (returns a value
     * without removing it) and @ref values_consumed (removes and returns a
     * value).
     *
     * A @ref Pool is neither copyable nor movable. A state that embeds a pool
     * is passed to @ref run by reference and never copied.
     *
     * Example: a resource allocator. The @c alloc rule creates a fresh resource
     * and deposits it in the pool. The @c free rule draws one of those resource
     * back out and releases it.
     *
     * @code{.cpp}
        struct Allocator
            : hegel::stateful::StateMachine<Allocator, std::set<int>> {
            // The pool is tied to a test case and cannot be copied, so it is
            // a member of the machine rather than part of the state.
            hegel::stateful::Pool<int> handles;
            int next_handle = 0;

            explicit Allocator(hegel::TestCase& tc)
                : StateMachine({.initial_state = {}}), handles(tc) {}

            std::vector<hegel::stateful::Rule<Allocator>> rules() {
                return {
                    hegel::stateful::Rule<Allocator>(
                        "alloc", [](hegel::TestCase&, Allocator& m) {
                            int h = m.next_handle++;
                            m.handles.add(h);
                            m.state.insert(h);
                        }),
                    hegel::stateful::Rule<Allocator>(
                        "free", [](hegel::TestCase& tc, Allocator& m) {
                            // draws a handle a prior alloc put in the pool
                            auto h = tc.draw(
                                "h",
                                hegel::stateful::values_consumed(m.handles));
                            m.state.erase(h);
                        }),
                };
            }
        };

        HEGEL_TEST(allocator_state_machine)(hegel::TestCase& tc) {
            Allocator machine(tc);
            hegel::stateful::run(machine, tc);
        }
     * @endcode
     *
     * @tparam T The type of variables in the pool.
     */
    template <typename T> class Pool {
      public:
        /**
         * @brief Creates an empty pool. Pools are tied to a test case. Do not
         * reuse one across test cases.
         *
         * @param tc The test case tied to the pool
         */
        explicit Pool(const TestCase& tc) : tc_(tc), pool_handle_(tc) {}

        /**
         * @brief Adds @p element to the pool. Overload for copying lvalues.
         *
         * @param element The element to add to the pool
         */
        void add(const T& element) {
            int64_t var_id = pool_handle_.add(tc_);
            // GCOVR_EXCL_START
            if (pool_.find(var_id) != pool_.end()) {
                throw std::runtime_error("unexpected variable id in map");
            }
            // GCOVR_EXCL_STOP
            pool_.emplace(var_id, element);
        }

        /**
         * @brief Adds @p element to the pool. Overload for moving rvalues.
         *
         * @param element The element to add to the pool
         */
        void add(T&& element) {
            int64_t var_id = pool_handle_.add(tc_);
            // GCOVR_EXCL_START
            if (pool_.find(var_id) != pool_.end()) {
                throw std::runtime_error("unexpected variable id in map");
            }
            // GCOVR_EXCL_STOP
            pool_.emplace(var_id, std::move(element));
        }

        /**
         * @brief Returns the number of variables in the pool.
         *
         * @return The number of variables in the pool
         */
        std::size_t size() const { return pool_.size(); }

        Pool(const Pool&) = delete;

      private:
        const TestCase& tc_;
        hegel::internal::PoolHandle pool_handle_;
        std::map<int64_t, T> pool_;

        friend class VariablesGenerator<T>;
    };

    /// @cond INTERNAL
    namespace detail {

        class TakenVariables {
          public:
            TakenVariables(const TestCase& tc,
                           hegel::internal::PoolHandle& pool)
                : tc_(tc), pool_(pool) {}
            TakenVariables(const TakenVariables&) = delete;
            TakenVariables& operator=(const TakenVariables&) = delete;
            ~TakenVariables() {
                for (int64_t variable : variables_) {
                    pool_.restore_unchecked(tc_, variable);
                }
            }

            void add(int64_t variable) { variables_.push_back(variable); }

            void keep_last() { variables_.pop_back(); }

            void restore() {
                while (!variables_.empty()) {
                    pool_.restore(tc_, variables_.back());
                    variables_.pop_back();
                }
            }

          private:
            const TestCase& tc_;
            hegel::internal::PoolHandle& pool_;
            std::vector<int64_t> variables_;
        };

        // A filtered consuming draw from a pool whose values `values` holds
        // by variable id. Each attempt consumes a variable the engine
        // chooses, in a span that is discarded when `predicate` rejects its
        // value. A rejected variable stays consumed until the attempts are
        // over, so no later attempt draws it again, and is then put back.
        // Only the accepted value leaves the pool.
        template <typename T>
        T
        draw_filtered_consumed(const TestCase& tc,
                               hegel::internal::PoolHandle& pool,
                               std::map<int64_t, T>& values, uint64_t label,
                               const std::function<bool(const T&)>& predicate) {
            namespace hi = hegel::internal;
            uint64_t attempt = hi::label(hi::LabelName::FilterAttempt);
            TakenVariables taken(tc, pool);
            std::optional<T> accepted;
            for (int i = 0; i < hi::filter_attempts && !accepted; ++i) {
                hi::start_span(tc, attempt);
                hi::start_span(tc, label);
                int64_t variable = pool.draw_variable(tc, true);
                taken.add(variable);
                hi::stop_span(tc);
                T& value = values.at(variable);
                if (predicate(value)) {
                    hi::stop_span(tc);
                    taken.keep_last();
                    accepted = std::move(value);
                    values.erase(variable);
                } else {
                    hi::stop_span(tc, true);
                }
            }
            taken.restore();
            if (!accepted) {
                tc.reject();
            }
            return std::move(*accepted);
        }

    } // namespace detail
    /// @endcond

    /// @cond INTERNAL
    // Concrete IGenerator for variables.
    template <typename T>
    class VariablesGenerator
        : public generators::detail::value_base_t<T, is_representable_v<T>> {
      public:
        explicit VariablesGenerator(Pool<T>& p, bool consume)
            : p_(p), consume_(consume) {}

        T do_draw(const TestCase& tc) const override {
            int64_t variable = p_.pool_handle_.draw_variable(tc, consume_);

            auto it = p_.pool_.find(variable);
            // GCOVR_EXCL_START
            if (it == p_.pool_.end()) {
                throw std::runtime_error(
                    "Pool state diverged between the engine and the "
                    "client, or a bug in the pool bookkeeping.");
            }
            // GCOVR_EXCL_STOP
            if (consume_) {
                auto val = std::move(it->second);
                p_.pool_.erase(it);
                return val;
            }
            return it->second;
        }

        uint64_t label() const override {
            return hegel::internal::label(
                consume_ ? hegel::internal::LabelName::PoolValuesConsumed
                         : hegel::internal::LabelName::PoolValuesReusable);
        }

        T do_draw_filtered(
            const TestCase& tc,
            const std::function<bool(const T&)>& predicate) const override {
            if (!consume_) {
                return IGenerator<T>::do_draw_filtered(tc, predicate);
            }
            return detail::draw_filtered_consumed(tc, p_.pool_handle_, p_.pool_,
                                                  this->label(), predicate);
        }

      private:
        Pool<T>& p_;
        bool consume_;
    };
    /// @endcond

    /// @name Variable pools
    /// @{

    /**
     * @brief Returns a value from the pool and removes it.
     *
     * A filter() on the returned generator removes only the value it
     * returns: it puts back every value its predicate rejected.
     *
     * @code{.cpp}
        HEGEL_TEST(pool_round_trip)(hegel::TestCase& tc) {
            hegel::stateful::Pool<int> pool(tc);
            auto original_set = tc.draw(
                "original_set", gs::sets(gs::integers<int>(), {.max_size =
     10}));

            for (int num : original_set) {
                pool.add(num);
            }

            std::set<int> returned_set;
            for (int i = 0; i < original_set.size(); i++) {
                returned_set.insert(
                    tc.draw(hegel::stateful::values_consumed(pool)));
            }

            assert(original_set == returned_set);
        }
     * @endcode
     *
     * @tparam T Element type
     * @param p The pool to draw from
     * @return An element of the pool
     */
    template <typename T> auto values_consumed(Pool<T>& p) {
        return generators::detail::handle_t<is_representable_v<T>, T>(
            std::make_shared<VariablesGenerator<T>>(p, true));
    }

    /**
     * @brief Returns a value from the pool without removing it.
     *
     * @code{.cpp}
        HEGEL_TEST(pool_reuse)(hegel::TestCase& tc) {
            hegel::stateful::Pool<int> pool(tc);
            auto sz = tc.draw("sz", gs::integers<uint8_t>());
            auto original_set = tc.draw(
                "original_set", gs::sets(gs::integers<int>(), {.max_size =
     sz}));

            for (int num : original_set) {
                pool.add(num);
            }

            for (int i = 0; i < original_set.size(); i++) {
                tc.draw(hegel::stateful::values_reusable(pool));
            }

            assert(pool.size() == original_set.size());
        }
     * @endcode
     *
     * @tparam T Element type
     * @param p The pool to draw from
     * @return An element of the pool
     */
    template <typename T> auto values_reusable(Pool<T>& p) {
        return generators::detail::handle_t<is_representable_v<T>, T>(
            std::make_shared<VariablesGenerator<T>>(p, false));
    }

    /// @cond INTERNAL
    template <typename T> class ConcurrentVariablesGenerator;
    /// @endcond

    /**
     * @brief A pool of values that concurrent workers can share.
     *
     * Store the pool in a concurrent state machine. Use @ref add to add a
     * value from a worker, @ref values_reusable to draw a copy without
     * removal, and @ref values_consumed to draw and remove a value.
     *
     * libhegel selects a value and updates the pool as an atomic operation.
     * A draw rejects the test case if the pool is empty.
     *
     * A @ref ConcurrentPool is not copyable.
     *
     * @tparam T The type of the values in the pool
     */
    template <typename T> class ConcurrentPool {
      public:
        /**
         * @brief Creates an empty pool.
         *
         * @param tc The test case
         */
        explicit ConcurrentPool(const TestCase& tc) : pool_handle_(tc) {}

        /**
         * @brief Adds a value to the pool.
         *
         * Call with the test case of the current worker.
         *
         * @param tc The test case of the current worker
         * @param value The value to add
         */
        void add(const TestCase& tc, T value) {
            std::lock_guard<std::mutex> lock(mutex_);
            int64_t variable = pool_handle_.add(tc);
            values_.emplace(variable, std::move(value));
        }

        /**
         * @brief Returns true if the pool contains no values.
         *
         * @return True if the pool contains no values
         */
        bool empty() const {
            std::lock_guard<std::mutex> lock(mutex_);
            return values_.empty();
        }

        /**
         * @brief Returns the number of values in the pool.
         *
         * @return The number of values in the pool
         */
        std::size_t size() const {
            std::lock_guard<std::mutex> lock(mutex_);
            return values_.size();
        }

        ConcurrentPool(const ConcurrentPool&) = delete;
        ConcurrentPool& operator=(const ConcurrentPool&) = delete;

      private:
        internal::PoolHandle pool_handle_;
        mutable std::mutex mutex_;
        std::map<int64_t, T> values_;

        friend class ConcurrentVariablesGenerator<T>;
    };

    /// @cond INTERNAL
    template <typename T>
    class ConcurrentVariablesGenerator
        : public generators::detail::value_base_t<T, is_representable_v<T>> {
      public:
        ConcurrentVariablesGenerator(ConcurrentPool<T>& pool, bool consume)
            : pool_(pool), consume_(consume) {}

        T do_draw(const TestCase& tc) const override {
            std::lock_guard<std::mutex> lock(pool_.mutex_);
            int64_t variable = pool_.pool_handle_.draw_variable(tc, consume_);
            if (consume_) {
                T result = std::move(pool_.values_.at(variable));
                pool_.values_.erase(variable);
                return result;
            } else {
                return pool_.values_.at(variable);
            }
        }

        uint64_t label() const override {
            return hegel::internal::label(
                consume_ ? hegel::internal::LabelName::PoolValuesConsumed
                         : hegel::internal::LabelName::PoolValuesReusable);
        }

        T do_draw_filtered(
            const TestCase& tc,
            const std::function<bool(const T&)>& predicate) const override {
            if (!consume_) {
                return IGenerator<T>::do_draw_filtered(tc, predicate);
            }
            std::lock_guard<std::mutex> lock(pool_.mutex_);
            return detail::draw_filtered_consumed(tc, pool_.pool_handle_,
                                                  pool_.values_, this->label(),
                                                  predicate);
        }

      private:
        ConcurrentPool<T>& pool_;
        bool consume_;
    };
    /// @endcond

    /**
     * @brief Returns a value from a concurrent pool and removes it.
     *
     * The draw rejects the test case if the pool is empty. A filter() on
     * the returned generator removes only the value it returns: it puts
     * back every value its predicate rejected.
     *
     * @tparam T The type of the values in the pool
     * @param pool The pool to draw from
     * @return A generator that consumes values from the pool
     */
    template <typename T> auto values_consumed(ConcurrentPool<T>& pool) {
        return generators::detail::handle_t<is_representable_v<T>, T>(
            std::make_shared<ConcurrentVariablesGenerator<T>>(pool, true));
    }

    /**
     * @brief Returns a copy of a value from a concurrent pool.
     *
     * The draw does not remove the value. It rejects the test case if the pool
     * is empty.
     *
     * @tparam T The type of the values in the pool
     * @param pool The pool to draw from
     * @return A generator that reuses values from the pool
     */
    template <typename T> auto values_reusable(ConcurrentPool<T>& pool) {
        return generators::detail::handle_t<is_representable_v<T>, T>(
            std::make_shared<ConcurrentVariablesGenerator<T>>(pool, false));
    }

    /**
     * @brief Arguments for the @ref Rule constructor.
     *
     * @code{.cpp}
        hegel::stateful::Rule<Stack>(
            {.name = "push",
             .weight = 6.0,
             .step = [](hegel::TestCase& tc, Stack& stack) { ... }});
     * @endcode
     *
     * @tparam T The state-machine type the rule acts on
     */
    template <typename T> struct RuleParams {
        /// The name of the rule.
        std::string name;
        /// A hint for how often to choose the rule, relative to the other
        /// rules. The engine rejects a weight that is not finite and positive.
        double weight = 1.0;
        /// The function the rule applies. See @ref Rule.
        std::function<void(TestCase&, T&)> step;
    };

    /**
     * @brief A rule is one possible action in a stateful test.
     *
     * @code{.cpp}
        auto push = hegel::stateful::Rule<std::vector<int>>(
            "push", [](hegel::TestCase& tc, std::vector<int>& stack) {
                stack.push_back(tc.draw(gs::integers<int>()));
            });
     * @endcode
     *
     * @tparam T The state-machine type the rule acts on
     */
    template <typename T> class Rule {
      public:
        /**
         * @brief Declares a new Rule
         *
         * @param name name of the rule
         * @param step function representing the step a rule takes. It mutates
         * the state in place, drawing any arguments it needs from the test
         * case. Always check preconditions with @c assume() before mutating. A
         * rule that rejects after mutating leaves the state partially modified.
         */
        explicit Rule(std::string name, std::function<void(TestCase&, T&)> step)
            : Rule(std::move(name), 1.0, std::move(step)) {}

        /**
         * @brief Declares a new Rule with a weight.
         *
         * @param name name of the rule
         * @param weight selection weight of the rule
         * @param step The function the rule applies
         */
        Rule(std::string name, double weight,
             std::function<void(TestCase&, T&)> step)
            : Rule(RuleParams<T>{std::move(name), weight, std::move(step)}) {}

        /**
         * @brief Declares a new Rule from named arguments.
         *
         * @param params The name, weight and step of the rule
         */
        explicit Rule(RuleParams<T> params)
            : name_(std::move(params.name)), weight_(params.weight),
              step_(std::move(params.step)) {}

        /**
         * @brief Returns the name of the rule.
         *
         * @return const std::string&
         */
        const std::string& name() const { return name_; }
        /**
         * @brief Returns the underlying step function of the rule.
         *
         * @return const std::function<void(TestCase&, T&)>&
         */
        const std::function<void(TestCase&, T&)>& step() const { return step_; }

        /**
         * @brief Returns the weight of the rule.
         *
         * @return The weight of the rule
         */
        double weight() const { return weight_; }

      private:
        std::string name_;
        double weight_;
        std::function<void(TestCase&, T&)> step_;
    };

    /**
     * @brief Arguments for the @ref Invariant constructor.
     *
     * @code{.cpp}
        hegel::stateful::Invariant<Stack>(
            {.name = "sorted",
             .always_check = true,
             .invariant = [](const Stack& stack) { ... }});
     * @endcode
     *
     * @tparam T The state-machine type the invariant checks
     */
    template <typename T> struct InvariantParams {
        /// The name of the invariant.
        std::string name;
        /// If true, check the invariant after every step or round instead of
        /// sampling it.
        bool always_check = false;
        /// If true, fault injection is paused for the duration of each check
        /// of the invariant.
        bool pause_faults = false;
        /// The predicate. It throws when the invariant is violated.
        std::function<void(const T&)> invariant;
    };

    /**
     * @brief An invariant is a predicate that must hold at any point in the
     * stateful test. They are evaluated in full on the initial and final state
     * and sampled at intermediate join points, unless declared always checked.
     * The invariant function should throw when the invariant is violated.
     *
     * An invariant declared with @c pause_faults asks the engine to pause
     * fault injection for the duration of each of its checks, so that inside
     * [Antithesis](https://antithesis.com/) no fault lands in the middle of
     * the check. Fault injection resumes when the check returns or throws.
     * Outside Antithesis the flag has no effect.
     *
     * @code{.cpp}
        std::vector<hegel::stateful::Invariant<Bank>> invariants() const {
            return {hegel::stateful::Invariant<Bank>(
                {.name = "balances_sum_to_total",
                 .pause_faults = true,
                 .invariant = [](const Bank& m) { m.verify_total(); }})};
        }
     * @endcode
     *
     * @tparam T The state-machine type the invariant checks
     */
    template <typename T> class Invariant {
      public:
        /**
         * @brief Declare a new invariant.
         *
         * @param name The name of the invariant
         * @param invariant The predicate, which throws when violated
         */
        explicit Invariant(std::string name,
                           std::function<void(const T&)> invariant)
            : Invariant(std::move(name), false, std::move(invariant)) {}

        /**
         * @brief Declare a new invariant that can skip sampling.
         *
         * @param name
         * @param always_check See InvariantParams::always_check
         * @param invariant
         */
        Invariant(std::string name, bool always_check,
                  std::function<void(const T&)> invariant)
            : Invariant(InvariantParams<T>{std::move(name), always_check, false,
                                           std::move(invariant)}) {}

        /**
         * @brief Declare a new invariant from named arguments.
         *
         * @param params The name, always_check and pause_faults flags and
         * predicate of the invariant
         */
        explicit Invariant(InvariantParams<T> params)
            : name_(std::move(params.name)),
              invariant_(std::move(params.invariant)),
              always_check_(params.always_check),
              pause_faults_(params.pause_faults) {}

        /**
         * @brief Returns the name of the invariant.
         *
         * @return const std::string&
         */
        const std::string& name() const { return name_; }
        /**
         * @brief Returns the function representing the predicate of the
         * invariant.
         *
         * @return const std::function<void(const T&)>&
         */
        const std::function<void(const T&)>& invariant() const {
            return invariant_;
        }
        /**
         * @brief Returns true if fault injection is paused while this
         * invariant is checked.
         *
         * @return bool
         */
        bool pause_faults() const { return pause_faults_; }

        /**
         * @brief Returns whether the invariant is checked after every step or
         * round instead of sampled.
         *
         * @return true if the invariant is not sampled
         */
        bool always_check() const { return always_check_; }

      private:
        std::string name_;
        std::function<void(const T&)> invariant_;
        bool always_check_;
        bool pause_faults_;
    };

    /**
     * @brief Arguments for the @ref StateMachine constructor.
     *
     * @tparam State The type of the state the rules act on
     */
    template <typename State> struct StateMachineParams {
        /// The state the first rule acts on.
        State initial_state;
    };

    /**
     * @brief Base class for a state machine. Holds the state and declares the
     * rules and the invariants that act on it.
     *
     * Derive from it with the deriving type as @p Derived and the state's type
     * as @p State, pass the initial state to this constructor, and define
     *
     * @code{.cpp}
        std::vector<Rule<Derived>> rules();
     * @endcode
     *
     * returning the actions the test may apply. Optionally override
     * @ref invariants to add predicates checked in full before the first step
     * and after the final step, and sampled between steps. Rules mutate
     * @ref state in place. Pass an instance to @ref run.
     *
     * @code{.cpp}
        struct Counter : hegel::stateful::StateMachine<Counter, int> {
            Counter() : StateMachine({.initial_state = 0}) {}

            std::vector<hegel::stateful::Rule<Counter>> rules() {
                return {hegel::stateful::Rule<Counter>(
                    "inc", [](hegel::TestCase&, Counter& m) { m.state++; })};
            }
        };
     * @endcode
     *
     * A machine may hold members besides the state, for anything the state's
     * type cannot carry. A @ref Pool, for instance, is tied to a test case and
     * is neither copyable nor movable.
     *
     * @tparam Derived The deriving state-machine type
     * @tparam State The type of the state the rules act on
     */
    template <typename Derived, typename State> class StateMachine {
      public:
        /// The type of the state the rules act on.
        using state_type = State;
        /**
         * @brief Builds a machine holding the given initial state.
         *
         * @code{.cpp}
         * Counter() : StateMachine({.initial_state = 0}) {}
         * @endcode
         *
         * @param params The initial state. See StateMachineParams.
         */
        explicit StateMachine(StateMachineParams<State> params)
            : state(std::move(params.initial_state)) {}

        /// The state the rules act on. Rules mutate it in place.
        State state;

        /**
         * @brief Invariants checked in full before the first step and after the
         * final step, and sampled between steps. Override to add them. Defaults
         * to none.
         *
         * @return const std::vector<Invariant<Derived>>&
         */
        std::vector<Invariant<Derived>> invariants() { return {}; }

      protected:
        ~StateMachine() = default;
    };

    /**
     * @brief Options for @ref run and @ref run_concurrent.
     */
    struct RunParams {
        /// The maximum number of steps a test case attempts. Each case runs
        /// at least one step and at most this many. Must be at least 1;
        /// @ref run rejects other values with @c std::invalid_argument.
        int64_t step_count = 50;
    };

    /// @cond INTERNAL
    template <typename T>
    void check_invariants(
        TestCase& tc, const T& state,
        const std::vector<Invariant<T>>& invariants,
        std::optional<std::reference_wrapper<internal::StateMachineHandle>>
            machine_handle = std::nullopt) {
        for (std::size_t index = 0; index < invariants.size(); ++index) {
            if (machine_handle.has_value() &&
                !machine_handle->get().should_check_invariant(
                    tc, static_cast<int64_t>(index))) {
                continue;
            }
            const Invariant<T>& inv = invariants[index];
            try {
                if (inv.pause_faults()) {
                    antithesis::with_faults_paused(
                        tc, [&](TestCase&) { inv.invariant()(state); });
                } else {
                    inv.invariant()(state);
                }
            } catch (...) {
                tc.note("Invariant " + inv.name() + " failed:");
                throw;
            }
        }
    }

    inline void check_step_count(const RunParams& params) {
        if (params.step_count < 1) {
            throw std::invalid_argument(
                "RunParams::step_count must be at least 1");
        }
    }
    /// @endcond

    /**
     * @brief Executes a concurrent stateful test with rules from @p machine.
     *
     * The runner starts @p max_concurrency worker threads. Libhegel selects
     * a concurrency level, how many of them run rules, from
     * @p min_concurrency through @p max_concurrency, and may change it
     * between rounds. Execution proceeds in rounds. For each round,
     * libhegel picks a random concurrency group. Every worker thread then runs
     * a short (possibly empty) random sequence of rules that belong to that
     * group concurrently with the other workers. A rule that belongs to
     * several groups is available in the rounds of each of them. The runner
     * waits for all workers to finish before it starts the next round.
     *
     * All invariants run before the first round and after the final round.
     * Between rounds, the runner samples each invariant independently.
     *
     * Raises @c std::invalid_argument if the machine declares no rules or if
     * the concurrency bounds are invalid.
     *
     * On a failing replay, the output shows each round, the concurrency level
     * whenever it changes, the active group, and the rules that each worker
     * applies, but the falsifying test case is not shrunk since the failure
     * may be dependent on thread scheduling. Under each round header, the
     * lines of each worker appear together, each prefixed with
     * `[worker N +T ms]`, the time since the test case started.
     *
     * @tparam M The state-machine type, deriving from
     * @ref ConcurrentStateMachine
     * @param machine The state machine that the workers share
     * @param tc The test case object
     * @param min_concurrency The minimum number of workers
     * @param max_concurrency The maximum number of workers
     * @param params Options for the run. See RunParams.
     */
    template <typename M>
    void run_concurrent(M& machine, TestCase& tc, int64_t min_concurrency,
                        int64_t max_concurrency, const RunParams& params = {}) {
        static_assert(std::is_base_of<ConcurrentStateMachine<M>, M>::value,
                      "run_concurrent() requires a machine deriving from "
                      "ConcurrentStateMachine<M>.");
        if (min_concurrency < 1 || min_concurrency > max_concurrency) {
            throw std::invalid_argument(
                "concurrency bounds must satisfy 1 <= min <= max");
        }
        check_step_count(params);

        std::vector<ConcurrentRule<M>> rules = machine.rules();
        std::vector<Invariant<M>> invariants = machine.invariants();
        if (rules.empty()) {
            throw std::invalid_argument(
                "Cannot run a concurrent state machine with no rules.");
        }

        std::vector<internal::RuleSpec> rule_specs;
        std::vector<internal::InvariantSpec> invariant_specs;
        std::vector<std::string> group_names;     // maps group ID to name
        std::map<std::string, int64_t> group_ids; // maps group name to ID
        rule_specs.reserve(rules.size());
        for (const ConcurrentRule<M>& rule : rules) {
            std::vector<int64_t> ids;
            ids.reserve(rule.groups().size());
            for (const std::string& group_name : rule.groups()) {
                auto [group, inserted] = group_ids.emplace(
                    group_name, static_cast<int64_t>(group_ids.size()));
                if (inserted) {
                    group_names.push_back(group_name);
                }
                ids.push_back(group->second);
            }
            rule_specs.push_back({rule.name(), std::move(ids), rule.weight()});
        }
        invariant_specs.reserve(invariants.size());
        for (const Invariant<M>& invariant : invariants) {
            invariant_specs.push_back(
                {invariant.name(), invariant.always_check()});
        }

        internal::StateMachineHandle machine_handle(
            tc, rule_specs, invariant_specs, min_concurrency, max_concurrency,
            params.step_count);
        if (!invariants.empty()) {
            tc.note("Checking invariants on the initial state.");
        }
        check_invariants(tc, machine, invariants);

        enum class EventKind { RoundDone, Invalid, Overrun, Control, Panicked };
        struct Event {
            EventKind kind = EventKind::RoundDone;
            std::optional<internal::CapturedException> exception;
        };
        struct RoundState {
            std::mutex mutex;
            std::condition_variable start;
            std::condition_variable done;
            uint64_t round_number = 0;
            bool stop = false;
            std::size_t num_workers_completed = 0;
            std::vector<Event> events;
            // The test case each worker draws from in the current round.
            std::vector<std::optional<TestCase>> cases;
        };

        auto classify = [] {
            Event event;
            event.exception = internal::capture_current_exception();
            try {
                std::rethrow_exception(event.exception->exception);
            } catch (const internal::HegelStopTest&) {
                event.kind = EventKind::Overrun;
            } catch (const internal::HegelLoopDone&) {
                event.kind = EventKind::Control;
            } catch (const internal::HegelReject&) {
                // not the same as rule rejection - entire test case is rejected
                // requires some worker race on cloned test cases with same
                // parent
                event.kind = EventKind::Invalid; // GCOVR_EXCL_LINE
            } catch (const std::invalid_argument&) {
                event.kind = EventKind::Control;
            } catch (...) {
                event.kind = EventKind::Panicked;
            }
            return event;
        };

        auto run_round = [&](std::size_t worker, TestCase& worker_tc) {
            try {
                while (true) {
                    int64_t rule_index = machine_handle.next_rule(
                        worker_tc, static_cast<int64_t>(worker));
                    if (rule_index == internal::state_machine_done) {
                        return Event{};
                    }
                    if (rule_index < 0 ||
                        static_cast<std::size_t>(rule_index) >= rules.size()) {
                        // GCOVR_EXCL_START
                        throw std::runtime_error(
                            "state_machine_next_rule returned out-of-range "
                            "rule index. Please report this as a bug.");
                        // GCOVR_EXCL_STOP
                    }

                    const ConcurrentRule<M>& rule =
                        rules[static_cast<std::size_t>(rule_index)];
                    worker_tc.note("Rule: " + rule.name() + " {");
                    try {
                        TestCase rule_tc = internal::block(worker_tc, 2);
                        rule.step()(rule_tc, machine);
                    } catch (const internal::HegelReject&) {
                        machine_handle.rule_rejected(
                            worker_tc, static_cast<int64_t>(worker));
                        internal::block(worker_tc, 2)
                            .note("Rule stopped early due to violated "
                                  "assumption.");
                    } catch (...) {
                        worker_tc.note("}");
                        Event event = classify();
                        if (event.kind == EventKind::Panicked) {
                            worker_tc.note("Rule " + rule.name() + " failed:");
                        }
                        return event;
                    }
                    worker_tc.note("}");
                }
            } catch (...) {
                return classify();
            }
        };

        std::size_t worker_count =
            static_cast<std::size_t>(machine_handle.concurrency());
        RoundState state;
        state.events.resize(worker_count);
        state.cases.resize(worker_count);
        std::vector<std::thread> workers;
        workers.reserve(worker_count);
        for (std::size_t worker = 0; worker < worker_count; ++worker) {
            workers.emplace_back([&, worker]() {
                uint64_t observed_round_number = 0;
                while (true) {
                    std::optional<TestCase> worker_tc;
                    {
                        std::unique_lock<std::mutex> lock(state.mutex);
                        state.start.wait(lock, [&] {
                            return state.stop ||
                                   state.round_number !=
                                       observed_round_number; // main thread
                                                              // started a
                                                              // new round
                        });
                        if (state.stop) {
                            return;
                        }
                        observed_round_number = state.round_number;
                        worker_tc = std::move(state.cases[worker]);
                        state.cases[worker].reset();
                    }

                    {
                        Event event = run_round(worker, *worker_tc);
                        std::lock_guard<std::mutex> lock(state.mutex);
                        state.events[worker] = std::move(event);
                        ++state.num_workers_completed;
                    }
                    state.done.notify_one();
                }
            });
        }

        auto stop_workers = [&] {
            {
                std::lock_guard<std::mutex> lock(state.mutex);
                state.stop = true;
            }
            state.start.notify_all();
            for (std::thread& worker : workers) {
                worker.join();
            }
        };

        try {
            std::optional<int64_t> noted_concurrency;
            while (true) {
                int64_t group = machine_handle.next_group(tc);
                if (group == internal::state_machine_done) {
                    break;
                }
                if (group < 0 ||
                    static_cast<std::size_t>(group) >= group_names.size()) {
                    // GCOVR_EXCL_START
                    throw std::runtime_error(
                        "state_machine_next_group returned an unknown group "
                        "index. Please report this as a bug.");
                    // GCOVR_EXCL_STOP
                }
                if (noted_concurrency != machine_handle.round_concurrency()) {
                    noted_concurrency = machine_handle.round_concurrency();
                    tc.note("Concurrency level: " +
                            std::to_string(*noted_concurrency));
                }
                {
                    std::lock_guard<std::mutex> lock(state.mutex);
                    tc.note("---------------- Round " +
                            std::to_string(state.round_number + 1) +
                            ": group \"" +
                            group_names[static_cast<std::size_t>(group)] +
                            "\" ----------------");
                    // Each worker prints into a clone made after the round's
                    // header, so its lines appear under that header.
                    for (std::size_t worker = 0; worker < worker_count;
                         ++worker) {
                        state.cases[worker] = tc.clone();
                        state.cases[worker]->set_worker(worker);
                    }
                    state.num_workers_completed = 0;
                    ++state.round_number;
                }
                state.start.notify_all();
                {
                    std::unique_lock<std::mutex> lock(state.mutex);
                    state.done.wait(lock, [&] {
                        return state.num_workers_completed == worker_count;
                    });
                }

                std::optional<std::size_t> control;
                bool saw_overrun = false;
                bool saw_invalid = false;
                std::optional<std::size_t> panic;
                // need to collect every event because the precedence is
                // control > overrun > invalid > panic > round complete
                for (std::size_t worker = 0; worker < worker_count; ++worker) {
                    switch (state.events[worker].kind) {
                    case EventKind::RoundDone:
                        break;
                        // GCOVR_EXCL_START
                    case EventKind::Invalid:
                        saw_invalid = true;
                        break;
                        // GCOVR_EXCL_STOP
                    case EventKind::Control:
                        if (!control.has_value()) {
                            control = worker;
                        }
                        break;
                    case EventKind::Overrun:
                        saw_overrun = true;
                        break;
                    case EventKind::Panicked:
                        if (!panic.has_value()) {
                            panic = worker;
                        }
                        break;
                    }
                }
                if (control.has_value()) {
                    state.events[*control].exception->rethrow();
                }
                if (saw_overrun) {
                    throw internal::HegelStopTest();
                }
                if (saw_invalid) {
                    throw internal::HegelReject(); // GCOVR_EXCL_LINE
                }
                if (panic.has_value()) {
                    state.events[*panic].exception->rethrow();
                }
                check_invariants(tc, machine, invariants,
                                 std::ref(machine_handle));
            }

            if (!invariants.empty()) {
                tc.note("Checking invariants on the final state.");
            }
            check_invariants(tc, machine, invariants);
        } catch (...) {
            stop_workers();
            throw;
        }
        stop_workers();
    }

    /**
     * @brief Executes a stateful test by repeatedly applying randomly chosen
     * rules from @p machine to it. Invariants run in full before the first
     * step and after the final step. Between steps, each invariant is sampled
     * independently. Rules mutate
     * @p machine in place. Raises @p std::invalid_argument if the machine
     * declares no rules.
     *
     * On a failing replay, each applied rule prints as @c "Step N: <name> {",
     * with the draws and notes the step makes indented beneath it, and a
     * failing rule or invariant is named right before its error.
     *
     * @code{.txt}
        Step 1: add {
          auto amount = 3;
        }
        Step 2: add {
          auto amount = 9;
        }
        Invariant nonneg failed:
     * @endcode
     *
     * Raises @c std::invalid_argument if RunParams::step_count is below 1.
     *
     * @tparam M The state-machine type, deriving from @ref StateMachine
     * @param machine The state machine, initialized by the caller and mutated
     * by its rules
     * @param tc The test case object
     * @param params Options for the run. See RunParams.
     */
    template <typename M>
    void run(M& machine, TestCase& tc, const RunParams& params = {}) {
        static_assert(
            std::is_base_of<StateMachine<M, typename M::state_type>, M>::value,
            "run() requires a machine deriving from "
            "StateMachine<M, State>.");
        check_step_count(params);
        std::vector<Rule<M>> rules = machine.rules();
        std::vector<Invariant<M>> invariants = machine.invariants();
        if (rules.empty()) {
            throw std::invalid_argument(
                "Cannot run a state machine with no rules.");
        }
        std::vector<internal::RuleSpec> rule_specs;
        rule_specs.reserve(rules.size());
        for (const Rule<M>& rule : rules) {
            rule_specs.push_back({rule.name(), {0}, rule.weight()});
        }

        std::vector<internal::InvariantSpec> invariant_specs;
        invariant_specs.reserve(invariants.size());
        for (const Invariant<M>& invariant : invariants) {
            invariant_specs.push_back(
                {invariant.name(), invariant.always_check()});
        }

        internal::StateMachineHandle machine_handle(
            tc, rule_specs, invariant_specs, 1, 1, params.step_count);
        if (!invariants.empty()) {
            tc.note("Checking invariants on the initial state.");
        }
        check_invariants(tc, machine, invariants);
        int64_t steps_run = 0;

        // Sequential stateful testing is modeled as a concurrent stateful test
        // with one group and one worker.
        while (machine_handle.next_group(tc) != internal::state_machine_done) {
            while (true) {
                int64_t next_rule_idx = machine_handle.next_rule(tc, 0);
                if (next_rule_idx == internal::state_machine_done) {
                    break;
                }
                // GCOVR_EXCL_START
                if (next_rule_idx < 0 ||
                    static_cast<size_t>(next_rule_idx) >= rules.size()) {
                    throw std::runtime_error(
                        "state_machine_next_rule returned out-of-range "
                        "rule index. Please report this as a bug.");
                }
                // GCOVR_EXCL_STOP
                internal::start_span(
                    tc, internal::label(internal::LabelName::StatefulRule));
                steps_run++;
                const Rule<M>& rule = rules[static_cast<size_t>(next_rule_idx)];
                tc.note("Step " + std::to_string(steps_run) + ": " +
                        rule.name() + " {");

                try {
                    // nest the draws the step makes under its "Step N" header.
                    {
                        TestCase step_tc = internal::block(tc, 2);
                        rule.step()(step_tc, machine);
                    }
                    tc.note("}");
                    internal::stop_span(tc);
                } catch (const internal::HegelReject&) {
                    machine_handle.rule_rejected(tc, 0);
                    internal::block(tc, 2).note(
                        "Rule stopped early due to violated assumption.");
                    tc.note("}");
                    internal::stop_span(tc, true);
                } catch (const internal::HegelStopTest&) {
                    tc.note("}");
                    internal::stop_span(tc);
                    throw;
                } catch (const internal::HegelLoopDone&) {
                    tc.note("}");
                    internal::stop_span(tc);
                    throw;
                } catch (...) {
                    tc.note("}");
                    tc.note("Rule " + rule.name() + " failed:");
                    internal::stop_span(tc);
                    throw;
                }
            }
            check_invariants(tc, machine, invariants, std::ref(machine_handle));
        }

        if (!invariants.empty()) {
            tc.note("Checking invariants on the final state.");
        }
        check_invariants(tc, machine, invariants);
    }
    /// @}

} // namespace hegel::stateful

#include <gtest/gtest.h>
#include <hegel/hegel.h>

#include <cstdlib>
#include <filesystem>
#include <fstream>
#include <functional>
#include <iterator>
#include <stdexcept>
#include <string>
#include <vector>

#include <sys/stat.h>

#include "common/utils.h"

namespace gs = hegel::generators;
namespace hs = hegel::stateful;
using hegel::tests::common::assert_matches_regex;

namespace {

    // Installs a fault-control program that appends its argument to a log,
    // then exits with status 3 for the argument `rejected` and 0 otherwise.
    class FaultControl {
      public:
        explicit FaultControl(const std::string& rejected) : dir_(make_dir()) {
            std::ofstream(dir_ / "fault-control")
                << "#!/bin/sh\necho \"$1\" >> " << (dir_ / "log")
                << "\n[ \"$1\" = " << rejected << " ] && exit 3\nexit 0\n";
            chmod((dir_ / "fault-control").c_str(), 0755);
            setenv("ANTITHESIS_FAULT_CONTROL", (dir_ / "fault-control").c_str(),
                   1);
        }
        FaultControl(const FaultControl&) = delete;
        FaultControl& operator=(const FaultControl&) = delete;
        ~FaultControl() {
            unsetenv("ANTITHESIS_FAULT_CONTROL");
            std::filesystem::remove_all(dir_);
        }

        std::string log() const {
            std::ifstream in(dir_ / "log");
            return {std::istreambuf_iterator<char>(in),
                    std::istreambuf_iterator<char>()};
        }

      private:
        static std::filesystem::path make_dir() {
            std::string tmpl =
                (std::filesystem::temp_directory_path() / "hegel-faults-XXXXXX")
                    .string();
            return mkdtemp(tmpl.data());
        }

        std::filesystem::path dir_;
    };

    hegel::Settings once() {
        hegel::Settings settings;
        settings.test_cases = 1;
        settings.database = hegel::Database::disabled();
        return settings;
    }

    template <class E>
    std::string message_of(const std::function<void(hegel::TestCase&)>& body) {
        try {
            hegel::test(body, once());
        } catch (const E& e) {
            return e.what();
        }
        ADD_FAILURE() << "no exception was thrown";
        return "";
    }

    struct Paused : hs::StateMachine<Paused, int> {
        explicit Paused(bool broken = false)
            : StateMachine({.initial_state = 0}), broken(broken) {}

        bool broken;

        std::vector<hs::Rule<Paused>> rules() {
            return {hs::Rule<Paused>(
                "step", [](hegel::TestCase&, Paused& m) { m.state++; })};
        }

        std::vector<hs::Invariant<Paused>> invariants() {
            return {hs::Invariant<Paused>({.name = "holds",
                                           .pause_faults = true,
                                           .invariant = [](const Paused& m) {
                                               if (m.broken) {
                                                   throw std::runtime_error(
                                                       "broken");
                                               }
                                           }})};
        }
    };

} // namespace

TEST(Antithesis, SetupCompleteReturnsOutsideAntithesis) {
    hegel::antithesis::setup_complete();
}

TEST(Antithesis, WithFaultsPausedRunsBetweenAPauseAndAnUnpauseAndCanDraw) {
    FaultControl faults("none");
    hegel::test(
        [&faults](hegel::TestCase& tc) {
            int drawn = hegel::antithesis::with_faults_paused(
                tc, [&faults](hegel::TestCase& tc) {
                    EXPECT_TRUE(faults.log().ends_with("--pause\n"));
                    return tc.draw(gs::just(7));
                });
            EXPECT_EQ(drawn, 7);
            EXPECT_TRUE(faults.log().ends_with("--pause\n--unpause\n"));
        },
        once());
}

TEST(Antithesis, WithFaultsPausedReturnsAReferenceOutsideAntithesis) {
    hegel::test(
        [](hegel::TestCase& tc) {
            int value = 3;
            int& ref = hegel::antithesis::with_faults_paused(
                tc, [&value](hegel::TestCase&) -> int& { return value; });
            EXPECT_EQ(&ref, &value);
        },
        once());
}

TEST(Antithesis, AFailingPauseIsAUsageError) {
    FaultControl faults("--pause");
    int calls = 0;
    std::string message =
        message_of<std::invalid_argument>([&calls](hegel::TestCase& tc) {
            hegel::antithesis::with_faults_paused(
                tc, [&calls](hegel::TestCase&) { calls++; });
        });
    assert_matches_regex(message,
                         "ANTITHESIS_FAULT_CONTROL=.*/fault-control --pause "
                         "exited with status 3");
    EXPECT_EQ(calls, 0);
    EXPECT_EQ(faults.log(), "--pause\n");
}

TEST(Antithesis, AFailingUnpauseIsAUsageError) {
    FaultControl faults("--unpause");
    int calls = 0;
    std::string message =
        message_of<std::invalid_argument>([&calls](hegel::TestCase& tc) {
            hegel::antithesis::with_faults_paused(
                tc, [&calls](hegel::TestCase&) { calls++; });
        });
    assert_matches_regex(message,
                         "ANTITHESIS_FAULT_CONTROL=.*/fault-control --unpause "
                         "exited with status 3");
    EXPECT_EQ(calls, 1);
    EXPECT_EQ(faults.log(), "--pause\n--unpause\n");
}

TEST(Antithesis, AnExceptionInWithFaultsPausedWinsOverAFailingUnpause) {
    FaultControl faults("--unpause");
    std::string message =
        message_of<std::runtime_error>([](hegel::TestCase& tc) {
            hegel::antithesis::with_faults_paused(
                tc, [](hegel::TestCase&) { throw std::runtime_error("boom"); });
        });
    EXPECT_EQ(message, "boom");
    EXPECT_TRUE(faults.log().ends_with("--pause\n--unpause\n"));
}

TEST(Antithesis, AFailingUnpauseInAPausingInvariantIsAUsageError) {
    FaultControl faults("--unpause");
    std::string message =
        message_of<std::invalid_argument>([](hegel::TestCase& tc) {
            Paused machine;
            hs::run(machine, tc);
        });
    assert_matches_regex(message,
                         "fault-control --unpause exited with status 3");
}

TEST(Antithesis, AFailingInvariantWinsOverAFailingUnpause) {
    FaultControl faults("--unpause");
    std::string message =
        message_of<std::runtime_error>([](hegel::TestCase& tc) {
            Paused machine(true);
            hs::run(machine, tc);
        });
    EXPECT_EQ(message, "broken");
}

TEST(Antithesis, WithFaultsPausedUnpausesWhenItsCallbackRejects) {
    FaultControl faults("none");
    int calls = 0;
    hegel::test(
        [&calls](hegel::TestCase& tc) {
            hegel::antithesis::with_faults_paused(
                tc, [&calls](hegel::TestCase& tc) {
                    tc.draw(gs::integers<int>());
                    calls++;
                    tc.assume(calls > 1);
                });
        },
        once());
    EXPECT_EQ(calls, 2);
    EXPECT_EQ(faults.log(), "--pause\n--unpause\n--pause\n--unpause\n");
}

TEST(Antithesis, AnExplicitTestCaseCannotPauseFaults) {
    FaultControl faults("none");
    int calls = 0;
    std::string message;
    try {
        hegel::test(
            [&calls](hegel::TestCase& tc) {
                hegel::antithesis::with_faults_paused(
                    tc, [&calls](hegel::TestCase&) { calls++; });
            },
            once(), {}, {hegel::ExplicitTestCase()});
    } catch (const std::invalid_argument& e) {
        message = e.what();
    }
    assert_matches_regex(message, "explicit test case does not have");
    EXPECT_EQ(calls, 0);
    EXPECT_EQ(faults.log(), "");
}

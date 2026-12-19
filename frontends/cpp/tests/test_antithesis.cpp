#include <gtest/gtest.h>
#include <hegel/hegel.h>

#include <cstdlib>
#include <filesystem>
#include <fstream>
#include <functional>
#include <iterator>
#include <optional>
#include <regex>
#include <stdexcept>
#include <string>
#include <utility>
#include <vector>

#include <sys/stat.h>

namespace gs = hegel::generators;
namespace hs = hegel::stateful;

namespace {

    // Sets or unsets an environment variable for one scope.
    class ScopedEnv {
      public:
        ScopedEnv(const char* name, std::optional<std::string> value)
            : name_(name) {
            if (const char* old = std::getenv(name)) {
                saved_ = old;
            }
            set(value);
        }
        ScopedEnv(const ScopedEnv&) = delete;
        ScopedEnv& operator=(const ScopedEnv&) = delete;
        ~ScopedEnv() { set(saved_); }

      private:
        void set(const std::optional<std::string>& value) {
            if (value.has_value()) {
                setenv(name_, value->c_str(), 1);
            } else {
                unsetenv(name_);
            }
        }

        const char* name_;
        std::optional<std::string> saved_;
    };

    // The script it installs appends its argument to `log`, then exits with
    // status 3 when that argument is the flag in `rejected`, and with 0
    // otherwise.
    class FaultControl {
      public:
        explicit FaultControl(const std::string& rejected)
            : dir_(make_dir()), env_("ANTITHESIS_FAULT_CONTROL",
                                     (dir_ / "fault-control").string()) {
            std::ofstream(dir_ / "fault-control")
                << "#!/bin/sh\n"
                   "echo \"$1\" >> \"$(dirname \"$0\")/log\"\n"
                   "[ \"$1\" = \"$(cat \"$(dirname \"$0\")/rejected\")\" ] "
                   "&& exit 3\n"
                   "exit 0\n";
            chmod((dir_ / "fault-control").c_str(), 0755);
            std::ofstream(dir_ / "rejected") << rejected;
            std::ofstream(dir_ / "log");
        }
        FaultControl(const FaultControl&) = delete;
        FaultControl& operator=(const FaultControl&) = delete;
        ~FaultControl() { std::filesystem::remove_all(dir_); }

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
        ScopedEnv env_;
    };

    hegel::Settings once() {
        hegel::Settings settings;
        settings.test_cases = 1;
        settings.database = hegel::Database::disabled();
        settings.derandomize = true;
        return settings;
    }

    bool ends_with(const std::string& text, const std::string& suffix) {
        return text.size() >= suffix.size() &&
               text.compare(text.size() - suffix.size(), suffix.size(),
                            suffix) == 0;
    }

    template <class E>
    std::string message_of(const std::function<void()>& body) {
        try {
            body();
        } catch (const E& e) {
            return e.what();
        }
        ADD_FAILURE() << "no exception was thrown";
        return "";
    }

    struct Paused : hs::StateMachine<Paused, int> {
        Paused() : StateMachine({.initial_state = 0}) {}

        std::vector<hs::Rule<Paused>> rules() {
            return {hs::Rule<Paused>(
                "step", [](hegel::TestCase&, Paused& m) { m.state++; })};
        }

        std::vector<hs::Invariant<Paused>> invariants() {
            return {hs::Invariant<Paused>({.name = "holds",
                                           .pause_faults = true,
                                           .invariant = [](const Paused&) {}})};
        }
    };

    void run_paused_machine() {
        hegel::Settings settings = once();
        settings.test_cases = 5;
        hegel::test(
            [](hegel::TestCase& tc) {
                Paused machine;
                hs::run(machine, tc);
            },
            settings);
    }

} // namespace

TEST(Antithesis, SetupCompleteReturnsOutsideAntithesis) {
    ScopedEnv env("ANTITHESIS_OUTPUT_DIR", std::nullopt);
    hegel::antithesis::setup_complete();
}

TEST(Antithesis, WithFaultsPausedRunsBetweenAPauseAndAnUnpauseAndCanDraw) {
    FaultControl faults("none");
    hegel::test(
        [&faults](hegel::TestCase& tc) {
            int drawn = hegel::antithesis::with_faults_paused(
                tc, [&faults](hegel::TestCase& tc) {
                    EXPECT_TRUE(ends_with(faults.log(), "--pause\n"));
                    return tc.draw(gs::just(7));
                });
            EXPECT_EQ(drawn, 7);
            EXPECT_TRUE(ends_with(faults.log(), "--pause\n--unpause\n"));
        },
        once());
}

TEST(Antithesis, WithFaultsPausedRunsAVoidCallback) {
    FaultControl faults("none");
    int calls = 0;
    hegel::test(
        [&calls](hegel::TestCase& tc) {
            hegel::antithesis::with_faults_paused(
                tc, [&calls](hegel::TestCase&) { calls++; });
        },
        once());
    EXPECT_EQ(calls, 1);
    EXPECT_EQ(faults.log(), "--pause\n--unpause\n");
}

TEST(Antithesis, WithFaultsPausedRunsItsCallbackOutsideAntithesis) {
    ScopedEnv env("ANTITHESIS_FAULT_CONTROL", std::nullopt);
    hegel::test(
        [](hegel::TestCase& tc) {
            int value = 3;
            int& ref = hegel::antithesis::with_faults_paused(
                tc, [&value](hegel::TestCase&) -> int& { return value; });
            EXPECT_EQ(&ref, &value);
        },
        once());
}

TEST(Antithesis, WithFaultsPausedUnpausesWhenItsCallbackThrows) {
    FaultControl faults("none");
    std::string message = message_of<std::runtime_error>([] {
        hegel::test(
            [](hegel::TestCase& tc) {
                hegel::antithesis::with_faults_paused(
                    tc, [](hegel::TestCase&) -> int {
                        throw std::runtime_error("boom");
                    });
            },
            once());
    });
    EXPECT_EQ(message, "boom");
    EXPECT_TRUE(ends_with(faults.log(), "--pause\n--unpause\n"));
}

TEST(Antithesis, AFailingPauseIsAUsageError) {
    FaultControl faults("--pause");
    int calls = 0;
    std::string message = message_of<std::invalid_argument>([&calls] {
        hegel::test(
            [&calls](hegel::TestCase& tc) {
                hegel::antithesis::with_faults_paused(
                    tc, [&calls](hegel::TestCase&) { calls++; });
            },
            once());
    });
    EXPECT_TRUE(std::regex_search(
        message, std::regex("ANTITHESIS_FAULT_CONTROL=.*/fault-control --pause "
                            "exited with status 3")))
        << message;
    EXPECT_EQ(calls, 0);
    EXPECT_EQ(faults.log(), "--pause\n");
}

TEST(Antithesis, AFailingUnpauseIsAUsageError) {
    FaultControl faults("--unpause");
    int calls = 0;
    std::string message = message_of<std::invalid_argument>([&calls] {
        hegel::test(
            [&calls](hegel::TestCase& tc) {
                hegel::antithesis::with_faults_paused(
                    tc, [&calls](hegel::TestCase&) { calls++; });
            },
            once());
    });
    EXPECT_TRUE(std::regex_search(
        message,
        std::regex("ANTITHESIS_FAULT_CONTROL=.*/fault-control --unpause "
                   "exited with status 3")))
        << message;
    EXPECT_EQ(calls, 1);
    EXPECT_EQ(faults.log(), "--pause\n--unpause\n");
}

TEST(Antithesis, AnExceptionInWithFaultsPausedWinsOverAFailingUnpause) {
    FaultControl faults("--unpause");
    std::string message = message_of<std::runtime_error>([] {
        hegel::test(
            [](hegel::TestCase& tc) {
                hegel::antithesis::with_faults_paused(tc, [](hegel::TestCase&) {
                    throw std::runtime_error("boom");
                });
            },
            once());
    });
    EXPECT_EQ(message, "boom");
    EXPECT_TRUE(ends_with(faults.log(), "--pause\n--unpause\n"));
}

TEST(Antithesis, AFailingPauseInAPausingInvariantIsAUsageError) {
    FaultControl faults("--pause");
    std::string message =
        message_of<std::invalid_argument>([] { run_paused_machine(); });
    EXPECT_TRUE(std::regex_search(
        message, std::regex("fault-control --pause exited with status 3")))
        << message;
}

TEST(Antithesis, AFailingUnpauseInAPausingInvariantIsAUsageError) {
    FaultControl faults("--unpause");
    std::string message =
        message_of<std::invalid_argument>([] { run_paused_machine(); });
    EXPECT_TRUE(std::regex_search(
        message, std::regex("fault-control --unpause exited with status 3")))
        << message;
}

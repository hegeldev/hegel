RELEASE_TYPE: patch

This patch adds `hegel_printer_speculative_value`, which reads the innermost speculative region open on a printer handle as a document of its own without closing it. It works on any handle, including a test case's print region, so a frontend can open a region around one draw's printing and read that draw's representation back before committing it, for example to supply it as an observation argument through `hegel_test_case_set_observation_data`. Free the result with `hegel_printer_value_result_free`.

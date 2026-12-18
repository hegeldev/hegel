module Observation = Observability_internal.Observation

let observe ~f run = Observability_internal.with_observer ~all_threads:false f run

let observe_all_threads ~f run =
  let callback observation = f (Thread.id (Thread.self ())) observation in
  Observability_internal.with_observer ~all_threads:true callback run
;;

module Observation = Observability_internal.Observation

let observe ~f run =
  Observability_internal.with_observer ~all_threads:false (fun _ -> f) run
;;

let observe_all_threads ~f run =
  Observability_internal.with_observer ~all_threads:true f run
;;

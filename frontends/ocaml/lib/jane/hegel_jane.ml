(** Core companion library for Hegel. See [hegel_jane.mli]. *)

open! Core
module G = Hegel.Generators
module T = G.Temporal

let first_date = Date.create_exn ~y:1 ~m:Jan ~d:1
let last_date = Date.create_exn ~y:9999 ~m:Dec ~d:31
let first_ofday = Time_ns.Ofday.start_of_day
let last_ofday = Time_ns.Ofday.start_of_next_day

let to_hegel_date d : T.Date.t =
  { year = Date.year d; month = Month.to_int (Date.month d); day = Date.day d }
;;

let to_core_date ({ year; month; day } : T.Date.t) =
  Date.create_exn ~y:year ~m:(Month.of_int_exn month) ~d:day
;;

let to_hegel_time t : T.Time.t =
  let ({ hr; min; sec; ms; us; ns; sign = _ } : Time_ns.Span.Parts.t) =
    Time_ns.Ofday.to_parts t
  in
  { hour = hr
  ; minute = min
  ; second = sec
  ; nanosecond = (ms * 1_000_000) + (us * 1_000) + ns
  }
;;

let to_ofday ({ hour; minute; second; nanosecond } : T.Time.t) =
  Time_ns.Ofday.create ~hr:hour ~min:minute ~sec:second ~ns:nanosecond ()
;;

let dates ?(min_date = first_date) ?(max_date = last_date) () =
  (G.with_printer [@mode portable])
    Date.sexp_of_t
    ((G.map [@mode portable])
       to_core_date
       (T.dates
          ~min_value:(to_hegel_date min_date)
          ~max_value:(to_hegel_date max_date)
          ()))
;;

let ofdays ?(min_ofday = first_ofday) ?(max_ofday = last_ofday) () =
  let ofdays_gen ~max_ofday =
    (G.with_printer [@mode portable])
      Time_ns.Ofday.sexp_of_t
      ((G.map [@mode portable])
         to_ofday
         (T.times
            ~min_value:(to_hegel_time min_ofday)
            ~max_value:(to_hegel_time max_ofday)
            ()))
  in
  if Time_ns.Ofday.( < ) max_ofday Time_ns.Ofday.start_of_next_day
  then ofdays_gen ~max_ofday
  else if Time_ns.Ofday.equal min_ofday Time_ns.Ofday.start_of_next_day
  then
    (G.with_printer [@mode portable])
      Time_ns.Ofday.sexp_of_t
      ((G.just [@mode portable]) Time_ns.Ofday.start_of_next_day)
  else
    (G.with_printer [@mode portable])
      Time_ns.Ofday.sexp_of_t
      ((G.composite [@mode portable]) (fun tc ->
         if Hegel.draw_silent tc (G.booleans ~p:0.01 ())
         then Time_ns.Ofday.start_of_next_day
         else
           Hegel.draw_silent
             tc
             (ofdays_gen ~max_ofday:Time_ns.Ofday.approximate_end_of_day)))
;;

let chars () =
  (G.make_characters [@mode portable]) ~of_char:Fun.id ~sexp_of:Char.sexp_of_t ()
;;

let time_spans
      ?(min_span = Time_ns.Span.min_value_representable)
      ?(max_span = Time_ns.Span.max_value_representable)
      ()
  =
  let ns_span_gen =
    G.integers
      ~min_value:(Time_ns.Span.to_int_ns min_span)
      ~max_value:(Time_ns.Span.to_int_ns max_span)
      ()
  in
  (G.with_printer [@mode portable])
    Time_ns.Span.sexp_of_t
    ((G.composite [@mode portable]) (fun tc ->
       Time_ns.Span.of_int_ns (Hegel.draw_silent tc ns_span_gen)))
;;

let times
      ?(min_time = Time_ns.min_value_representable)
      ?(max_time = Time_ns.max_value_representable)
      ()
  =
  let to_instant t : T.Instant.t =
    let ns = Time_ns.to_int_ns_since_epoch t in
    { second = Int.( /% ) ns 1_000_000_000; nanosecond = Int.( % ) ns 1_000_000_000 }
  in
  let of_instant ({ second; nanosecond } : T.Instant.t) =
    Time_ns.of_int_ns_since_epoch ((second * 1_000_000_000) + nanosecond)
  in
  (G.with_printer [@mode portable])
    Time_ns.Alternate_sexp.sexp_of_t
    ((G.map [@mode portable])
       of_instant
       (T.instants ~min_value:(to_instant min_time) ~max_value:(to_instant max_time) ()))
;;

let%template hash_tables keys values ?min_size ?max_size () =
  (G.make_hash_tables [@mode m])
    ~to_pairs:(fun table ->
      List.sort (Hashtbl.to_alist table) ~compare:(fun (a, _) (b, _) -> Poly.compare a b))
    ~of_pairs:Hashtbl.Poly.of_alist_exn
    ~sexp_of_t:Hashtbl.Poly.sexp_of_t
    keys
    values
    ?min_size
    ?max_size
    ()
[@@mode m = (nonportable, portable)]
;;

module Derive = struct
  include Hegel.Derive

  let hegel_generator_char = chars ()
  let sexp_of_char = Char.sexp_of_t

  module Date = struct
    include Date

    let hegel_generator = dates ()
  end

  module Time_ns = struct
    include Time_ns

    let hegel_generator = times ()

    module Span = struct
      include Span

      let hegel_generator = time_spans ()
    end

    module Ofday = struct
      include Ofday

      let hegel_generator = ofdays ()
    end
  end
end

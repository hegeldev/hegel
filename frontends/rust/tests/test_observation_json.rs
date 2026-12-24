use hegel::generators::{self as gs, Generator, PrintableGenerator};
use hegel::observability::ObservationJson::{self, Array, Bool, Float, Integer, Null, Object};
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};

fn string(s: &str) -> ObservationJson {
    ObservationJson::String(s.to_string())
}

#[test]
fn test_integers_are_integers() {
    assert_eq!(
        gs::integers::<i32>().observation_json(&-5),
        Some(Integer(-5))
    );
    assert_eq!(
        gs::integers::<i128>().observation_json(&i128::MIN),
        Some(Integer(i128::MIN))
    );
    assert_eq!(
        gs::integers::<u128>().observation_json(&(i128::MAX as u128)),
        Some(Integer(i128::MAX))
    );
}

#[test]
fn test_integers_beyond_i128_are_floats() {
    assert_eq!(
        gs::integers::<u128>().observation_json(&u128::MAX),
        Some(Float(u128::MAX as f64))
    );
}

#[test]
fn test_floats_are_floats_with_the_digits_they_print() {
    assert_eq!(gs::floats::<f64>().observation_json(&0.1), Some(Float(0.1)));
    assert_eq!(gs::floats::<f32>().observation_json(&0.1), Some(Float(0.1)));
    assert!(matches!(
        gs::floats::<f32>().observation_json(&f32::NAN),
        Some(Float(f)) if f.is_nan()
    ));
}

#[test]
fn test_booleans_and_unit_are_json_literals() {
    assert_eq!(gs::booleans().observation_json(&true), Some(Bool(true)));
    assert_eq!(hegel::tuples!().observation_json(&()), Some(Null));
}

#[test]
fn test_string_generators_give_strings() {
    let s = "x".to_string();
    assert_eq!(gs::text().observation_json(&s), Some(string("x")));
    assert_eq!(gs::characters().observation_json(&'x'), Some(string("x")));
    assert_eq!(gs::from_regex("x").observation_json(&s), Some(string("x")));
    assert_eq!(gs::emails().observation_json(&s), Some(string("x")));
    assert_eq!(gs::urls().observation_json(&s), Some(string("x")));
    assert_eq!(gs::domains().observation_json(&s), Some(string("x")));
    assert_eq!(gs::date_strings().observation_json(&s), Some(string("x")));
    assert_eq!(gs::time_strings().observation_json(&s), Some(string("x")));
    assert_eq!(
        gs::datetime_strings().observation_json(&s),
        Some(string("x"))
    );
    assert_eq!(gs::uuids().observation_json(&s), Some(string("x")));
    assert_eq!(
        gs::from_lark("start: \"x\"").observation_json(&s),
        Some(string("x"))
    );
}

#[test]
fn test_sequences_and_sets_are_arrays() {
    let ints = Some(Array(vec![Integer(1), Integer(2)]));
    assert_eq!(
        gs::vecs(gs::integers::<u8>()).observation_json(&vec![1, 2]),
        ints
    );
    assert_eq!(
        gs::arrays(gs::integers::<u8>()).observation_json(&[1, 2]),
        ints
    );
    assert_eq!(
        gs::btree_sets(gs::integers::<u8>()).observation_json(&BTreeSet::from([2, 1])),
        ints
    );
    assert_eq!(
        gs::hashsets(gs::integers::<u8>()).observation_json(&HashSet::from([1])),
        Some(Array(vec![Integer(1)]))
    );
    assert_eq!(
        hegel::tuples!(gs::integers::<u8>(), gs::booleans()).observation_json(&(1, true)),
        Some(Array(vec![Integer(1), Bool(true)]))
    );
}

#[test]
fn test_maps_are_objects_keyed_by_string_or_json_text() {
    assert_eq!(
        gs::btree_maps(gs::text(), gs::booleans())
            .observation_json(&BTreeMap::from([("k".to_string(), true)])),
        Some(Object(vec![("k".to_string(), Bool(true))]))
    );
    assert_eq!(
        gs::hashmaps(gs::integers::<u8>(), gs::booleans())
            .observation_json(&HashMap::from([(5, false)])),
        Some(Object(vec![("5".to_string(), Bool(false))]))
    );
}

#[test]
fn test_optionals_are_the_value_or_null() {
    let generator = gs::optional(gs::integers::<u8>());
    assert_eq!(generator.observation_json(&Some(3)), Some(Integer(3)));
    assert_eq!(generator.observation_json(&None), Some(Null));
}

#[test]
fn test_mapped_values_have_no_json() {
    let mapped = gs::integers::<u8>().map(|x| x * 2);
    assert_eq!(mapped.observation_json(&4), None);
    let flat_mapped = gs::integers::<u8>().flat_map(|_| gs::integers::<u8>());
    assert_eq!(flat_mapped.observation_json(&4), None);
    assert_eq!(gs::just(4).observation_json(&4), None);
}

#[test]
fn test_a_collection_with_an_element_without_json_has_none() {
    let mapped = || gs::integers::<u8>().map(|x| x);
    assert_eq!(gs::vecs(mapped()).observation_json(&vec![1]), None);
    assert_eq!(
        gs::vecs(mapped()).observation_json(&vec![]),
        Some(Array(vec![]))
    );
    assert_eq!(
        hegel::tuples!(gs::booleans(), mapped()).observation_json(&(true, 1)),
        None
    );
    assert_eq!(
        gs::btree_maps(mapped(), gs::booleans()).observation_json(&BTreeMap::from([(1, true)])),
        None
    );
    assert_eq!(
        gs::btree_maps(gs::booleans(), mapped()).observation_json(&BTreeMap::from([(true, 1)])),
        None
    );
    assert_eq!(gs::optional(mapped()).observation_json(&Some(1)), None);
}

#[test]
fn test_one_of_asks_each_alternative() {
    let mapped = || gs::integers::<u8>().map(|x| x).boxed_printable();
    let from_vec = gs::one_of(vec![mapped(), gs::integers::<u8>().boxed_printable()]);
    assert_eq!(from_vec.observation_json(&7), Some(Integer(7)));
    let from_macro = hegel::one_of!(gs::integers::<u8>().map(|x| x), gs::integers::<u8>());
    assert_eq!(from_macro.observation_json(&7), Some(Integer(7)));
    let first = hegel::one_of!(gs::integers::<u8>(), gs::integers::<u8>().map(|x| x));
    assert_eq!(first.observation_json(&7), Some(Integer(7)));
    let neither = hegel::one_of!(gs::just(1u8), gs::just(2u8));
    assert_eq!(neither.observation_json(&1), None);
}

#[test]
fn test_wrappers_keep_their_source_json() {
    let ints = gs::integers::<u8>;
    assert_eq!(
        ints().filter(|_| true).observation_json(&1),
        Some(Integer(1))
    );
    assert_eq!(
        ints().print_with(|_, _| {}).observation_json(&1),
        Some(Integer(1))
    );
    let generator = ints();
    let reference = &generator;
    assert_eq!(
        <&_ as Generator<u8>>::observation_json(&reference, &1),
        Some(Integer(1))
    );
    assert_eq!(ints().boxed().observation_json(&1), Some(Integer(1)));
    assert_eq!(
        ints().boxed_printable().observation_json(&1),
        Some(Integer(1))
    );
}

#[test]
fn test_print_as_debug_keeps_its_source_json() {
    struct Silent;
    impl Generator<u8> for Silent {
        fn do_draw(&self, _tc: &hegel::TestCase) -> u8 {
            0
        }
        fn observation_json(&self, value: &u8) -> Option<ObservationJson> {
            Some(Integer(i128::from(*value)))
        }
    }
    assert_eq!(
        Silent.print_as_debug().observation_json(&1),
        Some(Integer(1))
    );
}

#[test]
fn test_deferred_generators_ask_their_definition() {
    let definition = gs::deferred::<u8>();
    let generator = definition.generator();
    definition.set(gs::integers::<u8>());
    assert_eq!(generator.observation_json(&1), Some(Integer(1)));
}

#[test]
fn test_hand_written_alternatives_give_no_json_by_default() {
    struct Only;
    impl gs::Alternatives<u8> for Only {
        fn max_index(&self) -> usize {
            0
        }
        fn draw_at(&self, tc: &hegel::TestCase, _index: usize) -> u8 {
            tc.draw_silent(gs::integers::<u8>())
        }
    }
    assert_eq!(
        gs::one_of_from_alternatives(Only).observation_json(&1),
        None
    );
}

import * as gs from "../../src/generators/index.js";

interface Person {
  name: string;
  age: number;
}

interface Tagged {
  id: number;
  label?: string;
}

function silentAges(): gs.Generator<number> {
  return gs.integers();
}

export const inferred: gs.PrintableGenerator<{ name: string; age: number }> = gs.record({
  name: gs.text(),
  age: gs.integers(),
});

export const person: gs.PrintableGenerator<Person> = gs.record<Person>({
  name: gs.text(),
  age: gs.integers(),
});

export const tagged: gs.PrintableGenerator<Tagged> = gs.record<Tagged>({
  id: gs.integers(),
  label: gs.text(),
});

export const taggedWithoutLabel: gs.PrintableGenerator<Tagged> = gs.record<Tagged>({
  id: gs.integers(),
});

export const silentPerson: gs.Generator<Person> = gs.record<Person>({
  name: gs.text(),
  age: silentAges(),
});

// @ts-expect-error a record with a non-printable field cannot print
export const unprintablePerson: gs.PrintableGenerator<Person> = gs.record<Person>({
  name: gs.text(),
  age: silentAges(),
});

export function rejectsMismatchedSchemas(): void {
  // @ts-expect-error age must be a generator of numbers
  gs.record<Person>({ name: gs.text(), age: gs.text() });
  // @ts-expect-error age is required by Person
  gs.record<Person>({ name: gs.text() });
  // @ts-expect-error Person has no extra field
  gs.record<Person>({ name: gs.text(), age: gs.integers(), extra: gs.text() });
}

export function rejectsTupleSchemas(): void {
  // @ts-expect-error a record draws a plain object, not a tuple
  gs.record([gs.text(), gs.integers()]);
  // @ts-expect-error a record draws a plain object, not a tuple
  gs.record<[string, number]>([gs.text(), gs.integers()]);
}

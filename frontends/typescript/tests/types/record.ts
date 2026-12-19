import * as gs from "../../src/generators/index.js";

interface Person {
  name: string;
  age: number;
}

interface Tagged {
  id: number;
  label?: string;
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

export function rejectsMismatchedSchemas(): void {
  // @ts-expect-error age must be a generator of numbers
  gs.record<Person>({ name: gs.text(), age: gs.text() });
  // @ts-expect-error age is required by Person
  gs.record<Person>({ name: gs.text() });
}

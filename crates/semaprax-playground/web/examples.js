/** Each file is `examples/<file>.spx`; the first one opens with the page. */
export const EXAMPLES = [
  { file: "hello", title: "Print lines" },
  { file: "contracts", title: "A function with conditions" },
  { file: "broken-contract", title: "A call that breaks a condition" },
  { file: "shapes", title: "Variants and match" },
  {
    file: "matching-lines",
    title: "Arguments and standard input",
    arguments: ["apple"],
    stdin: "one apple\ntwo pears\nan apple pie\n",
  },
];

const values = [];
let seed = 7;
for (let i = 0; i < 3000; i++) {
  seed = (seed * 1103 + 12345) % 1000003;
  values.push(seed);
}
for (let i = 1; i < 3000; i++) {
  const item = values[i];
  let at = i;
  while (at > 0 && values[at - 1] > item) {
    values[at] = values[at - 1];
    at -= 1;
  }
  values[at] = item;
}
let check = 0;
for (let i = 0; i < 3000; i++) check = (check * 31 + values[i]) % 1000003;
console.log(check);

const values = [];
let seed = 7;
for (let i = 0; i < 4096; i++) {
  seed = (seed * 1103 + 12345) % 65536;
  values.push(seed);
}
const sum = (items) => {
  let total = 0;
  for (const item of items) total += item;
  return total;
};
let total = 0;
for (let round = 0; round < 60000; round++) total = (total + sum(values) + round) % 1000003;
console.log(total);

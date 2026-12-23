const build = (count) => {
  let text = "";
  for (let i = 0; i < count; i++) text += String(i);
  return Buffer.byteLength(text);
};
let total = 0;
for (let round = 0; round < 4000; round++) total += build(1000 + (round % 2));
console.log(total);

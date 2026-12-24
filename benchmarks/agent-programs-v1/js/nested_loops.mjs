let hits = 0;
for (let i = 0; i < 12000; i++) {
  for (let j = 0; j < 12000; j++) if ((i * j + j) % 7 === 3) hits += i - j;
}
console.log(hits);

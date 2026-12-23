let text = "";
for (let i = 0; i < 10; i++) text += "alpha,beta,gamma,delta\n";
const commas = (value) => {
  let count = 0;
  for (let index = 0; index < value.length; index++) if (value.charCodeAt(index) === 44) count += 1;
  return count;
};
let total = 0;
for (let round = 0; round < 40000; round++) total = (total * 31 + commas(text) + round) % 1000003;
console.log(total);

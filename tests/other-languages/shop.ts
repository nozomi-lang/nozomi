interface Item {
  name: string;
  price: number;
}

function total(items: Item[]): number {
  let sum = 0;
  for (const item of items) {
    sum += item.price;
  }
  return sum;
}

function size(n: number): string {
  switch (n) {
    case 0:
      return "none";
    case 1:
    case 2:
      return "few";
    default:
      return `many (${n})`;
  }
}

const items: Item[] = [
  { name: "tea", price: 3 },
  { name: "cake", price: 5 },
];
const sum = total(items);
if (sum > 5) {
  console.log(`${items.length} items cost ${sum}`);
} else {
  console.log("cheap");
}
console.log(size(sum), items[0].name);

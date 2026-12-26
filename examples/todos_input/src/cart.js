export function total(prices) {
  // TODO: take off the discount
  return prices.reduce((sum, price) => sum + price, 0)
}

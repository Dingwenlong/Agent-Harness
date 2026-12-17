import { getPrice } from "./price";

export function checkout(quantity: number) {
  return quantity * getPrice();
}

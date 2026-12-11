"""Read and write invoices as delimited text."""

import csv
from decimal import Decimal


def read_rows(path):
    with open(path, encoding="utf-8", newline="") as source:
        reader = csv.reader(source, skipinitialspace=True)
        return [
            [cell.strip() for cell in row]
            for row in reader
            if any(cell.strip() for cell in row)
        ]


def write_rows(path, rows):
    with open(path, "w", encoding="utf-8", newline="") as target:
        csv.writer(target).writerows(rows)


def parse_amount(text):
    """The amount in `text`, negative when in brackets."""
    digits = text.strip().replace("$", "").replace(",", "")
    bracketed = digits.startswith("(") and digits.endswith(")")
    try:
        amount = Decimal(digits.strip("()") or "0")
    except ArithmeticError as error:
        raise ValueError(f"not an amount: {text!r}") from error
    return -amount if bracketed else amount


def parse_row(cells):
    if len(cells) != 3:
        raise ValueError(f"expected 3 cells, got {len(cells)}")
    name, count, cost = (cell.strip() for cell in cells)
    if not name:
        raise ValueError("a row needs a name")
    if not count.isdigit():
        raise ValueError(f"not a quantity: {count!r}")
    quantity, price = int(count), parse_amount(cost)
    return {"name": name, "quantity": quantity, "total": quantity * price}

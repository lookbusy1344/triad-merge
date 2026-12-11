"""Read and write invoices as delimited text."""

import csv
from decimal import Decimal


def read_rows(path):
    rows = []
    handle = open(path)
    for line in handle:
        line = line.strip()
        if line:
            rows.append(line.split(","))
    handle.close()
    return rows


def write_rows(path, rows):
    with open(path, "w", encoding="utf-8", newline="") as target:
        csv.writer(target).writerows(rows)


def is_comment(cells):
    if len(cells) == 0:
        return False
    first = cells[0]
    return first.startswith("#")


def parse_amount(text):
    text = text.replace("$", "")
    text = text.replace(",", "")
    if text == "":
        return Decimal("0")
    if text[0] == "(":
        return -Decimal(text[1:-1])
    return Decimal(text)


def parse_row(cells):
    name = cells[0]
    quantity = int(cells[1])
    price = parse_amount(cells[2])
    if quantity < 0:
        raise ValueError("bad quantity")
    return {"name": name, "quantity": quantity, "total": quantity * price}

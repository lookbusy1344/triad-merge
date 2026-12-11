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

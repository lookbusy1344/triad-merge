"""Print the invoice in a file."""

import sys

from invoice.parser import parse_row, read_rows
from invoice.report import render


def main():
    print(render([parse_row(cells) for cells in read_rows(sys.argv[1])]))


if __name__ == "__main__":
    main()

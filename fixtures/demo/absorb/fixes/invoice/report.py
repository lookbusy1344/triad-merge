"""Print an invoice as a table."""


def render(lines):
    """The invoice as a table: names on the left, numbers on the right."""
    rows = [
        (line["name"], str(line["quantity"]), f"{line['total']:.2f}")
        for line in lines
    ]
    widths = [max(map(len, column)) for column in zip(*rows)]
    return "\n".join(
        f"{name:<{widths[0]}}  {count:>{widths[1]}}  {total:>{widths[2]}}"
        for name, count, total in rows
    )


def grand_total(lines):
    return sum(line["total"] for line in lines)

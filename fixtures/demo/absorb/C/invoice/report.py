"""Print an invoice as a table."""


def render(lines):
    text = ""
    for line in lines:
        text += line["name"]
        text += " "
        text += str(line["quantity"])
        text += " "
        text += str(line["total"])
        text += "\n"
    return text


def grand_total(lines):
    return sum(line["total"] for line in lines)

"""Discounts on invoice lines."""

from decimal import Decimal


def discount_rate(quantity):
    if quantity >= 100:
        rate = Decimal("0.15")
    elif quantity >= 50:
        rate = Decimal("0.10")
    elif quantity >= 10:
        rate = Decimal("0.05")
    else:
        rate = Decimal("0")
    return rate


def apply_discount(total, quantity):
    return total * (1 - discount_rate(quantity))

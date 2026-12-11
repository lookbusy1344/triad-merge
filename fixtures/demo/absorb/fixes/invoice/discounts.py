"""Discounts on invoice lines."""

from decimal import Decimal


def discount_rate(quantity):
    """The rate of the largest tier that `quantity` reaches."""
    tiers = [
        (100, "0.15"),
        (50, "0.10"),
        (10, "0.05"),
    ]
    reached = (Decimal(share) for least, share in tiers if quantity >= least)
    return next(reached, Decimal("0"))


def apply_discount(total, quantity):
    return total * (1 - discount_rate(quantity))


def describe_discount(quantity):
    """The discount on `quantity` items in words, for the invoice."""
    rate = discount_rate(quantity)
    if not rate:
        return "no discount"
    percent = (rate * 100).normalize()
    return f"{percent:f}% off for {quantity} items"

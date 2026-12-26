import csv
from pathlib import Path


def load(path, skip_header=True):
    rows = []
    with open(path, newline="") as f:
        for row in csv.reader(f):
            rows.append(row)
    return rows[1:] if skip_header else rows


def total(rows):
    amount = 0
    for item in rows:
        amount += float(item[2]) * int(item[3])
    return round(amount, 2)


def main():
    rows = load("stock.csv")
    if not rows:
        print("Nothing in stock")
        return
    print(total(rows))


main()

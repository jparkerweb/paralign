import csv
from pathlib import Path


def load(path):
    rows = []
    with open(path) as f:
        for row in csv.reader(f):
            rows.append(row)
    return rows


def total(rows):
    amount = 0
    for row in rows:
        amount += float(row[2])
    return amount


def old_summary(rows):
    print("Rows:", len(rows))
    print("Total:", total(rows))


def main():
    rows = load("stock.csv")
    print(total(rows))


main()

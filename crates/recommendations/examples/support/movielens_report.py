"""Summarise public per-user rankings. Uses only the Python standard library."""
import argparse
from collections import Counter, defaultdict
import csv
from functools import lru_cache
from itertools import combinations
import math
from pathlib import Path
import random
from statistics import mean, median

CUTS = (5, 10, 24)


def read_metadata(directory, cutoff):
    counts = Counter()
    genres = {}
    if (directory / "u.data").exists():
        with (directory / "u.data").open() as ratings:
            for row in ratings:
                _, title, _, time = row.split()
                if int(time) < cutoff:
                    counts[int(title)] += 1
        with (directory / "u.item").open(encoding="latin-1") as titles:
            for row in titles:
                fields = row.strip().split("|")
                genres[int(fields[0])] = frozenset(
                    i for i, flag in enumerate(fields[6:]) if flag == "1"
                )
    else:
        with (directory / "ratings.dat").open() as ratings:
            for row in ratings:
                _, title, _, time = row.split("::")
                if int(time) < cutoff:
                    counts[int(title)] += 1
        with (directory / "movies.dat").open(encoding="latin-1") as titles:
            for row in titles:
                title, _, tags = row.rstrip().split("::")
                genres[int(title)] = frozenset(tags.split("|"))
    return genres, counts


def ids(text):
    return [int(i) for i in text.split("|") if i]


def bootstrap(differences):
    rng = random.Random(8765)
    samples = sorted(sum(rng.choices(differences, k=len(differences))) / len(differences)
                     for _ in range(2000))
    return samples[49], samples[1949]


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument("data_directory", type=Path)
    parser.add_argument("per_user_csv", type=Path)
    parser.add_argument("output_directory", type=Path)
    args = parser.parse_args()
    args.output_directory.mkdir(parents=True, exist_ok=True)
    with args.per_user_csv.open() as src:
        rows = list(csv.DictReader(src))
    genres, counts = read_metadata(args.data_directory, int(rows[0]["cutoff"]))
    total = sum(counts.values())
    discount = [1.0 / math.log2(i + 2) for i in range(24)]
    baseline = {(int(r["user"]), r["votes"]): set(ids(r["picks"]))
                for r in rows if r["method"] == "incumbent"}

    @lru_cache(maxsize=100_000)
    def pair(a, b):
        x, y = genres[a], genres[b]
        return (1.0 - len(x & y) / len(x | y), int(x == y)) if x and y else (None, None)

    results = defaultdict(dict)
    coverage = defaultdict(set)
    for row in rows:
        u = int(row["user"])
        key = (row["votes"], row["method"])
        truth = set(ids(row["truth"]))
        picks = ids(row["picks"])
        assert len(picks) == len(set(picks))
        coverage[key].update(picks)
        wins = [(i, title) for i, title in enumerate(picks) if title in truth]
        observed = truth & baseline[(u, row["votes"])]
        stats = {}
        for k in CUTS:
            ranks = [i for i, _ in wins if i < k]
            stats[f"recall{k}"] = len(ranks) / len(truth)
            stats[f"ndcg{k}"] = sum(discount[i] for i in ranks) / sum(discount[:min(k, len(truth))])
            stats[f"hit{k}"] = int(bool(ranks))
        stats["mrr24"] = 1.0 / (1 + wins[0][0]) if wins else 0.0
        stats["candidate_recall"] = int(row["retrieved_hits"]) / len(truth)
        stats["candidate_size"] = int(row["retrieved"])
        stats["novelty_bits"] = mean(math.log2(total / counts[i]) for i in picks) if picks else 0.0
        pairs = [pair(min(a, b), max(a, b)) for a, b in combinations(picks, 2)]
        known = [(d, same) for d, same in pairs if d is not None]
        stats["diversity"] = mean(d for d, _ in known) if known else None
        stats["same_genres"] = mean(same for _, same in known) if known else None
        stats["hits"] = len(wins)
        stats["retained"] = len(observed & set(picks))
        stats["baseline_hits"] = len(observed)
        stats["targets"] = len(truth)
        stats["rank_us"] = int(row["rank_us"])
        results[key][u] = stats

    with (args.output_directory / "summary.csv").open("w", newline="") as out:
        writer = None
        for key, by_user in results.items():
            values = list(by_user.values())
            item = {"votes": key[0], "method": key[1], "users": len(values),
                    "coverage": len(coverage[key]) / len(counts)}
            for name in values[0]:
                observed = [v[name] for v in values if v[name] is not None]
                if name == "rank_us":
                    item["median_rank_us"] = median(observed)
                elif name in {"hits", "baseline_hits", "targets", "retained"}:
                    item[name] = sum(observed)
                else:
                    item[name] = mean(observed) if observed else ""
            if writer is None:
                writer = csv.DictWriter(out, fieldnames=list(item))
                writer.writeheader()
            writer.writerow(item)

    with (args.output_directory / "paired.csv").open("w", newline="") as out:
        writer = csv.writer(out)
        writer.writerow(["votes", "metric", "delta", "lower95", "upper95", "wins", "ties", "losses"])
        for votes in ("false", "true"):
            a, b = results[votes, "incumbent"], results[votes, "head-recent"]
            assert a.keys() == b.keys()
            for metric in ("ndcg5", "ndcg10", "ndcg24", "recall10", "recall24"):
                diff = [b[u][metric] - a[u][metric] for u in sorted(a)]
                low, high = bootstrap(diff)
                writer.writerow([votes, metric, mean(diff), low, high, sum(x > 0 for x in diff),
                                 diff.count(0), sum(x < 0 for x in diff)])


if __name__ == "__main__":
    main()

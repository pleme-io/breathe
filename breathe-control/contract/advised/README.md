# advised: the contract for algorithms that take advice

An algorithm holds the limits. Advice may move a decision inside them. No advice is a
mode, not a failure. Wire `1`, revision `1.1` (2027-01-01). 1.1 adds `patience_windows`, `unproven` and §7.

| File | What |
|---|---|
| `advised.schema.yaml` | the types, in the dialect `forge-gen` renders (`go-types`, `rust-types`, `blue-types`) |
| `vectors/advice.json` | the one door from a claim to advice |
| `vectors/mode.json` | all 504 inputs, each with its one mode |
| `vectors/sleep.json` | when to sleep, and who decided |
| `vectors/cost.json` | the cost of a gap, and the bound |
| `vectors/history.json` | the adviser without a model |
| `vectors/gain.json`, `range.json` | a gain with luck taken out |
| `vectors/kept.json`, `leavings.json` | what a visit leaves: proven, guarded, capped, removed by results |
| `vectors/practice.json` | the share of work that runs as alone |
| `vectors/account.json` | one account through its windows: trust up, down, away |
| `vectors/order.json` | which waiting chore comes first |
| `CONTRACT.b3` | BLAKE3 of every file above but this one; a copy records it |

**Why it lives here.** The first user of the rules is the band law next door, and its
tests write these vectors, so a rule and its vectors change in one commit. The folder
holds data only: YAML and JSON, nothing to build and no Rust to read. An implementation in
another language copies the folder, renders its types, and runs every vector.

All numbers are whole. Times are milliseconds (`_ms`), money is billionths of one
currency (`_nano`), shares are thousandths (`_milli`). Every number fits in 53 bits.
`up` rounds to the next whole number towards plus infinity.

## 1. Advice

`admit(expected, advice, now)` gives the advice, or why there is none. The first reason
that applies, in this order:

1. nothing was sent: `silent`.
2. `malformed`, with the first fault of: `shape` (does not decode against the schema),
   `value` (not exactly the one field its question asks for: `next-gap` has `gap_ms`,
   `next-demand` has `demand`), `sure` (above 1000), `ends-before-made`
   (`until < made`), `lives-too-long` (`until - made > longest_life`), `no-version`,
   `no-evidence`. The `value` fault is judged by the question the advice itself names.
3. `foreign`: another question or subject, or an adviser that is not listed (kind and
   version).
4. `future`: `made > now`.
5. `old`: `until < now`. At `until` itself the advice still exists.

`sure_milli` is recorded and decides nothing. Advice that is refused still has its price.

## 2. Modes

`been = been_here or trust != unearned`. `not visiting = away if been, else alone`.

| First that applies | Mode |
|---|---|
| not `declared` | not visiting |
| presence `declared` or `blind` | `blind` |
| presence `off`, `absent`, `unreachable`, `over-budget` | not visiting |
| budget `spent`, age `old` or `missing`, trust `lost` | not visiting |
| trust `unearned` | `shadow` |
| trust `earned` | `advised` |

`presence` has the words of the model-socket contract. `declared` there means "named, never
seen to answer"; a caller that trusts that passes `reachable`.

Three layers decide: **alone** (defaults and history), **left** (a number an earlier visit
tuned, §6), **advice**. `alone` hears the first, `advised` all three, the other modes the
first two. Turning the model off takes away the third layer and nothing else. With
nothing left, `shadow`, `away` and `blind` decide exactly as `alone`. Every `Decision`
says in `from` which layer made it, and in `picked` which leaving and which ones let it
pass.

`away` is **not** always better than `alone`. What was left can hurt when work changes.
That is measured in each window (§5) and repaired (§6), never assumed.

**The floor is practised.** Piece of work number `n` runs as `alone`, without asking and
without leavings, whatever its mode would be, when `mix(n) mod 1000 < practice_milli`.
`mix` is SplitMix64 on unsigned 64-bit numbers that wrap:

```
z = n + 0x9E3779B97F4A7C15
z = (z xor (z >> 30)) * 0xBF58476D1CE4E5B9
z = (z xor (z >> 27)) * 0x94D049BB133111EB
mix = z xor (z >> 31)
```

## 3. Sleep

Being awake costs its time. A cold start costs `b = break_even_ms`. Work that comes at or
before the moment of sleep finds the machine awake.

```
cost(gap, after) = gap            when gap <= after
                   after + b      else
best(gap)        = min(gap, b)
```

The worst case `W` is declared (`worst_milli`, at least 2000); the weight follows and is
never declared: `w = 1000 / (worst_milli - 1000)`.

```
long(W)  = floor(b * 1000 / (worst_milli - 1000))      = floor(w * b)
short(W) = floor(b * (worst_milli - 1000) / 1000)      = floor(b / w)
within(x) = x held between long(worst) and short(worst)
```

`choose(rule, mode, alone, left, allowed, said)`:

1. `base = within(left)` from `left`, when there is one and the mode is not `alone`;
   otherwise `within(alone)` from `alone`.
2. Only in `advised`: said `long` gives `min(base, within(long(allowed)))`, said `short`
   gives `max(base, within(short(allowed)))`. Source `advice` when that differs from
   `base`, else the source of `base`.

`allowed` is how far trust goes now (§5). Advice may come late or change: at each moment,
sleep when `idle >= choose(what is known now)`.

**The bounds, exact on whole numbers, no slack for rounding:**

| For | Cost at most |
|---|---|
| advice on the right side of `b`, there from the start | `(1 + w) * best`, with the `w` of `allowed`, while `allowed <= worst` |
| anything at all: wrong, late, flapping, any tuned number, any mode | `(1 + 1/w) * best = worst_milli / 1000 * best` |

The second follows from one fact: every moment from `long(worst)` to `short(worst)` keeps
it, and `within` admits no other. It needs whole gaps: with `after = floor(w*b)` the
shortest gap that pays a cold start is `after + 1 > w*b`.

Right advice `short` never saves anything: below `b` the rule alone is already the best. It
pays only where it is wrong by little. Dropping `short` before `choose` keeps both bounds.

## 4. History

Counts of gaps in `bins` bins of `bin_ms`, and one more for everything longer. When the
number of gaps reaches `memory`, every count is halved (floor) and the total counted again.

The bin at a share `s` is the first one where `1000 * (sum of counts up to and with it) >=
s * total`. `low` is the lower edge of the bin at `low_milli`; `high` is the last tick of the
bin at `high_milli`, missing when that is the extra bin.

| First that applies | Answer |
|---|---|
| fewer than `least` gaps | `too-few`, no window |
| `low >= b` | `gap_ms = low` |
| `high` exists and `high < b` | `gap_ms = high` |
| else | `too-wide` |

A shape needs `low_milli <= high_milli <= 1000` and `memory > least`.

## 5. The account

**Three lines for the same work.** Each gap that was not practised is played again three
times: `alone` with `alone_ms`, `away` with the leaving picked by its `facts` (§6), `present`
with advice on top. Advice told after the `away` moment changes nothing; otherwise
`after = max(choose(advised), told_at)`. `away - present - paid` is what the visit was worth.
`alone - away` is the inheritance; below zero, what was left hurts. In `lines`, `present`
equals `away` while the stand is not `earned`.

**The floor.** Practised work is in none of the three. Its cost is measured
(`practised_ms`), and `floor_nano = sum * nano_per_ms * others / practised`, rounded down,
with the numbers of pieces; missing when nothing was practised. It is the `alone` line as
lived. Where playing again is exact the two agree up to luck. Where they drift apart,
believe the floor: the replay or the algorithm alone has rotted. Judging uses the replay,
because it compares the same gaps and a small share is mostly luck.

**Gain.** Samples with the same `evidence` are one group; `m` groups, `S` the sum, `Q` the
sum of squares of the group savings, `c` the size of the largest group, `R` the range.

```
L     = 693148 * (luck_bits + 1 + ceil(log2(tries)))           ln 2 in millionths
V     = up((m*Q - S*S) / (m - 1))
slack = up(sqrt(up(V * 2*L / 1000000)))
      + up(7 * R * c * L * m / (3 * (m - 1) * 1000000))
lower = S - slack - paid          missing when m < 2
```

This is the empirical Bernstein bound (Maurer and Pontil, 2009), rounded against the gain.
In one window `lower` is above the true gain at most 1 time in `2^luck_bits`, **if** the groups are
independent and alike. Above zero: *proven*. The products need more than 64 bits; where
they do not fit in a signed 128-bit number, `lower` is missing.

**Range.** Sleep moves from a moment in `[f0, f1]` to one in `[t0, t1]`:
`range = max(b, f1 - t0) + max(b, t1 - f0)`, negative differences are 0. Times
`nano_per_ms`. For the visit at `allowed`: `f` holds the smallest and largest `away`
moment of the window, `t0 = min(f0, long(allowed))`, `t1 = max(f1, short(allowed))`. For a
leaving: `f` holds the smallest and largest `within(alone_ms)` of the gaps it applies to, `t`
is its own moment twice. Without gaps every moment is `b`.

**Trust** has `rungs` steps: `allowed(r) = 2000 + floor((worst - 2000) * r / rungs)`, and 2000
without trust. `tries = rungs`. Closing a window, with `gain(r)` = advice over what was
left at `allowed(r)`:

| Stand | Window | Next |
|---|---|---|
| `away n` | | `n - 1`; `shadow` when `n` was 1 or the window *invites* |
| `shadow`, `earned` | no advice and nothing paid on work that was not practised | the same |
| `shadow` | some rung proven | `earned` at the lowest one |
| | none proven, some `saved > paid`, nothing paid | the same, `unproven` stays |
| | none proven, some `saved > paid`, and paid | `unproven + 1`; `away` when that reaches `patience_windows` |
| | else | `away` |
| `earned r` | `saved <= paid` | `away` |
| | not proven | `earned floor(r/2)`, `shadow` below 1 |
| | proven, and `r + 1` is proven and brings more | `earned r+1` |
| | proven | the same |

Every step into `shadow` starts with `unproven` 0. The first time away lasts `away_windows`, each next one twice as long up to
`longest_away_windows`; a proven window while `earned` sets it back. Up is slow and needs
proof, down is fast and needs none. `visit` in `closed` is the gain that decided: in
`shadow` at the lowest proven rung, else at the top; in `earned` at its rung.

**How long a window must be.** The second part of `slack` does not shrink with quiet work:
with 4 rungs and `luck_bits` 5 it alone is about 26 cold starts. A window that saves less
than that proves nothing, however good the advice is, and a paid shadow then ends by
`patience_windows`. So: gaps in a window > 30 x `b` / (what one gap is expected to save).

## 6. Leavings

A leaving is made only for a **proven** gain, on work it was not made from. It has a name, one
sentence, its maker, the cases it was made from (at least one), a guard and a date.

**Guard.** A list of signs that it does *not* apply: a fact `below` or `above` a number. A fact
that is not known is such a sign too. `pick(facts)` takes the first active leaving, in the
order below, without a sign. Each one before it *passed over*. With none, the next way is
`alone`.

**Order.** Active ones first; then the better `latest` gain per witness (compare
`saved_a * witnesses_b` with `saved_b * witnesses_a`); then the earlier `learned`; then the
name by its bytes.

**Adding**, the first that applies:

| | Answer |
|---|---|
| the name is there, set aside or not | `name-taken` |
| fewer than `cap` active | `room` |
| no active one has `used >= least_uses` | `too-early` |
| the last of those in order is as good as the new one or better | `weaker` |
| else | `pushed-out`: that one is set aside, the new one is in |

**Closing a window.** For each leaving, also those set aside, in this order:

1. add how often it decided (`used`, and `last_used_ms = now`) and how often it passed over.
2. Its gain: every gap that was not practised and that its guard allows, whether it decided
   there or not, each its own group, against `alone`, `tries = 1`. No gaps: stop here.
3. `latest` is that gain.
4. Active, and `used >= least_uses`: `aside` when `saved <= paid`; else `fading` when
   `2 * saved * witnesses(kept_for) < saved(kept_for) * witnesses`; else `holds`.

Then sort; those set aside with a proven `latest` come back as `holds`, best first, while there
is room; sort again. `invite` when one went from `holds` to another worth in step 4.

Removal goes by results, never by age. Nothing is deleted: set aside is off, and looked at
again for nothing. Judging comes first, but the window itself is played with the leavings as
they stood when it began, and `closed.leavings` is the order after it.

## 7. Which chore first

Work whose worth grows back while it waits. `worth` is what doing it now brings,
`worth_next` what it would bring one step later, `waited` the steps since it was last done.

```
index = worth - cost - waited * (worth_next - worth)
```

Above zero, waiting longer no longer pays (the Whittle index of work that grows back by
itself). `patient(chores, room)`: the `overdue` ones first (the caller says so when a debt is
beyond its declared limit), then those with an index above zero; each part with the highest
index first, equal ones by the bytes of their names; at most `room`. The rest waits, also
when there is room.

## 8. Room left

Not built, names taken: `Chore` with `vectors/chore.json` (`wakes`, `alone`, `friend`, `gain`,
`cap`, `worst`) and `Change` with `vectors/change.json` (`writer`, `band`, `step`, `pause`,
`until`, `distance_from_default`). A chore's worst case and a writer's trust are an `Account`;
a change that earned its place is a `Leaving`, and its guard, cap and removal are
those of §6; who did it is an `Adviser`. New fields are a
new revision; a changed meaning is a new wire number.

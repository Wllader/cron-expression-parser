# Design choices

## Range-checked field types (const generics)

All five field types are instances of a single generic newtype, `RangedU8<Tag, MIN, MAX>`, where the bounds are const generic parameters. `Minute`, `Hour`, `DayOfMonth`, `Month` and `DayOfWeek` are type aliases, generated together with their tags by a small macro.

The field is private, so values can only be created through two range-checked constructors:
- `TryFrom<u8>` - the fallible one, returning `Err(OutOfRange)`, for input we don't control (parsing),
- `new` - a `const fn` that panics on an out-of-range value, for values known to be valid (constants, tests). In a `const` context, an invalid value becomes a compile error.

The check in `new` is a plain `assert!`, not a `debug_assert!` - the rest of the code (masks, month lengths, chrono conversions) relies on the range, so it has to hold in release builds too.

Everything shared - `new`, `get`, `Debug`, `Display`, `TryFrom`, `From<_> for u32` and `TimeElement` - is written once, generically. Field-specific behaviour goes into an impl on one concrete instantiation, e.g. `impl Month { ... }` with the month lengths.

The bounds are `u8` specifically, because on stable Rust the type of a const parameter can't depend on another generic parameter. Every cron field fits into a `u8`, so this costs nothing.

The `Tag` parameter isn't strictly needed today - all five ranges differ, so the bounds alone would already make the types distinct. It is there for two reasons:
- it gives each type its name, so `Debug` prints `Minute(7)` rather than a generic name,
- it keeps fields with the same range apart - a seconds field (`0..=59`) would otherwise be the very same type as `Minute`.

Originally, the field types were built on the nightly-only `pattern_types` feature, as an experiment. They let the compiler use the unused values as niches (making `Option<Minute>` 1 byte instead of 2), but the code never stores such values, so the benefit was unused. Moving to stable lost nothing the code relied on, and removed all `unsafe` code.

## Token representation and normalization

In cron expressions, we distinguish multiple tokens that can be used: Literals, Wildcards, Ranges, Steps, RangeSteps and Lists.

We can merge some of them - namely Ranges, Steps and RangeSteps - into a single structure, which I decided to do for my `Token` enum. On paper this is a data tradeoff, since with every range, I need to store a default value for its step (`1`), but it simplifies some decision logic. In practice it costs nothing: `Range<Minute>` is 3 bytes, while `Token` is 24 bytes either way, because its size is dictated by the `Vec` inside the `List` variant.

If I didn't care about memory footprint at all, all cron tokens could be represented as Lists - which are useful, but are also easy to get on demand, instead of storing them all the time.

This overlap of possible token representations implies a need for a normal form, in which we will store tokens that represent the same semantics but came in a different form - e.g. minutes written as `*` vs `0-59`.

I implemented some normalization - the kind that shows up the most - so full ranges normalize to wildcards, ranges over a single element (`6-6`) normalize to a literal (`6`), and lists containing a wildcard (`1,*,5`, or `1,0-59,5` after its full range normalizes) collapse into a wildcard. A stepped range ending at the field's maximum is printed in its short form (`10-59/25` as `10/25`); without a step, the end stays (`10-59`), since a bare `10` would mean the single value.

Other such cases could be found - single-element lists could be normalized to literals too, or parts of lists that are consecutive could be normalized to ranges (and those could then be queried for overlaps, merged, and possibly the whole list could normalize to a single range or even a wildcard). Those I didn't bother with, as that would go beyond what typical cron parsers do.

## Bitmasks for field sets

For a fast search, we need an alternative representation that is easy to query. One alternative was an array of booleans, but I like my memory footprint slim. A `u64` encoding fits every `TimeElement` as a presence flag, and is easy to both write and read with bit shifts.

The bigger win is speed, though. The question the search keeps asking is "what is the next allowed value from here?" With a bool array, that is a loop over up to 60 entries. With a mask, it is one shift and one `trailing_zeros` (`Mask::next_in`), which compiles down to a single CPU instruction on modern hardware. Membership (`contains`) and overlap checks (`intersects`, used when rejecting impossible dates) are single bitwise operations too.

Masks are generic over the `TimeElement` they are tracking, for two reasons:
- nicer API
- compile-time prohibited interaction of masks of two different kinds

## Search algorithm for the next match

For a fast lookup, we always try to skip the longest period first. `next_since` is an odometer-style search: it walks the fields from the coarsest to the finest (month, day, hour, minute), and for each one:

1. finds the next allowed value that is not smaller than the current one - a single shift and `trailing_zeros` on the field's mask (`Mask::next_in`),
2. if there is none, carries over into the next larger unit (no month left - next year, no hour left - next day, ...) and resets all smaller units,
3. if the allowed value lies ahead, jumps to it and resets all smaller units,
4. if the current value already matches, moves on to the finer field.

Since the search goes from coarse to fine, the first time all fields match is the earliest match.

Days need some extra work, because day-of-month and day-of-week are judged together (see the day rule below), and they don't share a numbering. Within one month, though, the weekday of every day follows from the weekday of the 1st:

```
weekday(d) = (first_weekday + d - 1) mod 7
```

So for the month the cursor is in, `day_mask` turns the weekday mask into a day-of-month mask:

1. rotate the 7-bit weekday mask right by the weekday of the 1st - bit `i` now means "day `i + 1` falls on an allowed weekday",
2. repeat that week five times by multiplying with `1 | 1<<7 | 1<<14 | 1<<21 | 1<<28` - the week fits into 7 bits, so the shifted copies never overlap, and the multiplication works like OR-ing them together,
3. shift it left by one, so bit `d` means day `d`, like in the day-of-month mask,
4. combine it with the day-of-month mask by the day rule (`|` when both fields are restricted, `&` otherwise),
5. keep only the days that exist in this month (`1..=num_days_in_month`), so e.g. the 31st never comes up in April.

The result is an ordinary `Mask<DayOfMonth>`, so the day stage jumps with `next_in` like every other field, and a month without a matching day simply carries over into the next one.

Iterating over minutes with roll-over would work, but an 8-year search could take over 4 million steps. With jumps, a search takes under 3 loop iterations on average. The worst case I measured is 25 - `0 0 29 2 *` waiting for the leap day across 2100, which visits a few months in each of the 8 years.

The first version stepped through days one at a time and checked the day rule on each. That version lives on in the tests as a reference, and a test checks that both searches agree across tens of thousands of combinations of expressions and starting times.

My approach is often to build a nice-to-use API from the ground up, which makes implementing algorithms easier down the line. The `next_since` function is such an example - the `Cursor` trait provides the calendar jumps, the masks stored in `Expression` answer the "next allowed value" questions, and the loop itself reads almost like the description above.

The 8-year search limit is not arbitrary - it is the smallest safe one. The longest gap between two occurrences of a valid date is February 29 across a non-leap century year: 2096 to 2104, exactly 8 years. The limit could be made configurable (an env variable or a config file, if actual deployment should happen), but anything lower than 8 would break expressions like `0 0 29 2 *`.

## Day-of-month vs. day-of-week rule

In cron, usually when neither of the day fields is a wildcard, we should match on either one, while if one is a wildcard, we wait for both to match at the same time. "Usually" because this is the behaviour of Vixie cron, which most modern implementations follow, rather than a formal standard.

The either-one case surprises people, so an example. Starting from December 1st, 2026:

| Expression | Fires on | Why |
|---|---|---|
| `0 0 13 * *` | Sun 13 Dec, Wed 13 Jan, ... | only day-of-month is restricted |
| `0 0 * * 5` | Fri 4 Dec, Fri 11 Dec, Fri 18 Dec, ... | only day-of-week is restricted |
| `0 0 13 * 5` | Fri 4 Dec, Fri 11 Dec, Sun 13 Dec, Fri 18 Dec, ... | both restricted - the 13th **or** any Friday, not "Friday the 13th" |

This rule is applied when building the day mask for a month (`Expression::day_mask`) - the day-of-month and weekday masks are OR-ed when both are restricted, and AND-ed otherwise.

## Rejecting impossible dates at parse time

Some expressions are syntactically valid but can never fire, e.g. `0 0 30 2 *` (February 30th). Those are rejected right away with `cron::Error::ImpossibleDate`, instead of letting every `next_since` call search the full 8 years and return `None`.

The check (`has_possible_date`) works on the masks: it finds the longest month the month field allows (31, 30 or 29 days - February counted with its leap day) and checks that the smallest allowed day-of-month fits into it.

It only runs when day-of-week is a wildcard. When day-of-week is restricted and day-of-month is not, any day of month is allowed; when both are restricted, the either-one rule applies and some matching weekday always comes. So `0 0 30 2 1` is valid - it fires on every Monday in February.

Parsing is handled through `FromStr` implemented on both `Token` and `Expression`.

The former takes care of the normalization described earlier and produces errors on invalid input.

The latter turns the parsed tokens into the compact form described below - the normalized text and one mask per field. If we chose the bool-array alternative, keeping the masks from the get-go would be more memory demanding, but storing a few `u64`s is quite alright and we don't need to manage a lazy-loading mechanism.

The `Expression` part is also where possible errors are short-circuited and delegated to the call site (typically `.parse()`).

## Slim `Expression`

The search only ever needs the masks, so `Expression` doesn't keep the parsed tokens. It stores:
- the normalized text of the expression (e.g. `*/15 9-17 * * 1-5`), as a `Box<str>`,
- one mask per field,
- a flag saying whether both day fields are restricted (for the day rule).

That brings the struct from 168 bytes (five `Token`s plus the masks) down to 64, plus the text on the heap. The text is a `Box<str>` rather than a `String`: it never changes after parsing, so it needs no spare capacity - the box is just a pointer and a length (16 bytes instead of 24), and its heap allocation is exactly as long as the text.

The text is still needed, because masks lose the structure of a field - `*/15` and `0,15,30,45` produce the same mask. It serves three things:
- `Display` simply prints it,
- the field accessors (`minute()`, `hour()`, ...) parse their part of it on each call and return a fresh `Token`,
- the hand-written `Debug` shows those tokens instead of raw bit patterns.

The accessors are cheap but not free. This is the same trade-off `std::path::Path` makes: it stores a string, and methods like `file_name()` or `extension()` scan it on every call, without any prefix in their names. Parsing a field of a few characters is in the same category.

Re-parsing relies on the stored text always being valid and meaning the same as the original. Normalization is stable - parsing the printed form gives back the same masks and the same text - and a test checks exactly that over a set of varied expressions, so the `unwrap()` in the accessors can't fire.

## Error handling

As described above, the errors that can occur while parsing expressions are all encapsulated by the `cron::Error` enum. It implements `Display` and `std::error::Error`, so it works with `?` in functions returning `Box<dyn Error>`, and with crates like `anyhow`.

Searching for the next match returns `Option` instead. A `None` can come from two places: the 8-year limit running out, or a date past the maximum representable year in `NaiveDateTime`. Since impossible dates are rejected at parse time and 8 years is always enough for a valid date, the first can't happen for an accepted expression. That leaves only the end of representable time, so in practice `next_since` always returns `Some`.

## Public API

I aimed for an API that feels like the standard library, so that using it needs no reading of documentation:

```rust
let expr: Expression = "0 9-17/2 * * 1-5".parse()?;
let next = expr.next_since(since);
let week: Vec<_> = expr.upcoming_since(since).take_while(|t| *t < since + TimeDelta::weeks(1)).collect();
```

Parsing goes through `FromStr` rather than a free `parse` function. That is the idiomatic way to turn a string into a value in Rust: it works with `str::parse` and type inference, with `?` (thanks to `cron::Error` implementing `std::error::Error`), and with any code that is generic over `FromStr`. `Display` goes the other way and prints the normalized form, so an expression round-trips through a string.

Times are `chrono::DateTime<Utc>` instead of raw Unix timestamps. The type itself says that the value is in UTC and has no unit to get wrong (seconds vs. milliseconds), and it formats nicely when printed. A caller who works with timestamps is one call away in each direction - `DateTime::from_timestamp(ts, 0)` and `.timestamp()`.

Every operation comes in two flavours:
- `next` and `upcoming` start from the current time, for the common case,
- `next_since` and `upcoming_since` start from a given moment, which makes them deterministic - all the tests use these.

`Upcoming` is a lazy iterator over consecutive matches. It borrows the expression instead of cloning it, computes each match only when asked, and composes with the usual iterator adapters (`take`, `take_while`, `filter`, ...). It also implements `FusedIterator`, and `Clone`, so an iterator can be forked at any point.

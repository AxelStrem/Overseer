// Body weight: one weigh-in a day, and what it says read beside the food.
// -
// The food comes from a calorie tracker whose days are a calendar, `Days`, through the FOOD
// mount. Its source is read from the document made from this one, which brings it in:
//     - FOOD (source="calories.os/tracker_v2/Days", lazy=false)
// Left lazy, as here, nothing is brought in and the page is the weigh-ins alone: the trend,
// the summary and the brackets, without the food's figures, the water, maintenance or the
// next morning's estimate.

tab body_weight (label="Weight", mutable=true) {

    text header (markdown=true) = "# Body Weight (golden)"

    mount FOOD (source="calories/calories.os/tracker_v2/Days", mutable=false, hidden=true) { }

    div (hidden=true) {
        // How many days back each look-back reaches: 0 is the day itself. A formula has no
        // range of numbers to count over, so the days it reads are counted from this list.
        list Back (entry=int) {
            - 0
            - 1
            - 2
            - 3
            - 4
            - 5
            - 6
            - 7
            - 8
            - 9
            - 10
            - 11
            - 12
            - 13
            - 14
            - 15
            - 16
            - 17
            - 18
            - 19
            - 20
        }

        // The water a gram of food holds above what is usual, in kg. The body keeps extra
        // sodium at blood strength, about 8 g of salt to a litre of water, so a gram of salt
        // holds about 0.12 kg. A gram of glycogen is stored with about 3 g of water, and
        // about 1.3 g of carbohydrate makes one, so a gram of carbohydrate holds about
        // 0.004 kg while glycogen is filling. Rules of thumb, to be fitted to this eater's
        // own data once there are a few months of it.
        float salt_water = 0.12
        float carbs_water = 0.004
        // Kilocalories to a kilo of body fat.
        float kcal_per_kg = 7700
        // Whether there is a calorie tracker to read: a read of one that is not there is an
        // error, and its count is none.
        bool has_food (hidden=true, mutable=false) = $(FOOD/Days.count() > 0)

        div Day (layout="vertical", alignment="center", margin=0, padding=2, spacing=2) {
            // The weigh-in is what the page is about, so it is first and largest, bold, and in a
            // teal of its own - the chart's blue is protein's here.
            float kg (label="", precision=1, alignment="center", value-padding=0, font-size=14px, font-weight="bold", font-color="#14b8a6") = null
            // The day's food, as the calories document totals it: calories and protein on one row,
            // added sugar and salt in grams on the next, a small gap between the two of a row, so
            // the figures sit as a block in the middle of the cell rather than a thin column. Each
            // is marked with an icon and a colour of its own - a flame red-orange, then beef blue,
            // candy violet, a salt crystal amber - so a figure says what it is without a label too
            // wide for a phone's month cell. The icon is the label, as a value's `prefix` draws an
            // icon as its text. Hidden on a day with nothing eaten rather than blanked through
            // `shown`, which would leave the icon; a row goes with its figures. The rows are
            // unnamed, so the figures keep their addresses, `Days.at(...)/kcal` and the rest.
            div (layout="horizontal", alignment="center", margin=0, padding=0, spacing=6, border-style=none, hidden=$(kcal == 0 && protein == 0)) {
                float kcal (label="<icon=flame color=#f0603a>", layout="horizontal", hover-text="kcal eaten", hidden=$(kcal == 0), precision=0, alignment="center", value-padding=0, margin=0, padding=0, font-size=10px, font-color="#f0603a", mutable=false) = $(/body_weight/has_food ? (FOOD/Days.at(date())/logged_calories) : 0)
                float protein (label="<icon=beef color=#4A90E2>", layout="horizontal", hover-text="protein, g", hidden=$(protein == 0), precision=0, alignment="center", value-padding=0, margin=0, padding=0, font-size=10px, font-color="#4A90E2", mutable=false) = $(/body_weight/has_food ? (FOOD/Days.at(date())/totals/protein) : 0)
            }
            div (layout="horizontal", alignment="center", margin=0, padding=0, spacing=6, border-style=none, hidden=$(protein == 0 && sugar == 0 && salt == 0)) {
                float sugar (label="<icon=candy color=#c77dd6>", layout="horizontal", hover-text="added sugar, g", hidden=$(protein == 0 && sugar == 0), precision=0, alignment="center", value-padding=0, margin=0, padding=0, font-size=10px, font-color="#c77dd6", mutable=false) = $(/body_weight/has_food ? (FOOD/Days.at(date())/totals/sugar_added) : 0)
                float salt (label="<icon=hexagon color=#e2a24a>", layout="horizontal", hover-text="salt, g", hidden=$(protein == 0 && salt == 0), precision=1, alignment="center", value-padding=0, margin=0, padding=0, font-size=10px, font-color="#e2a24a", mutable=false) = $(/body_weight/has_food ? (FOOD/Days.at(date())/totals/salt) : 0)
            }
            date day (hidden=true) = $(date())

            // The estimates below are rules of thumb, not measurements: worked out for every
            // day, shown in the Estimates panel and drawn on the chart, never in the cell.
            // They read only what was written - weigh-ins and food - and never another day's
            // estimate, which a day out of view that nobody wrote does not work out.

            // Trend, read as the "dry weight": the mean of the weigh-ins in the seven days up
            // to this one, empty when there were none. The same seven days, fourteen days
            // earlier, say how fast it moves.
            int weighed (hidden=true, mutable=false) = $(/body_weight/Back.filter(|n| n < 7).map(|n| /body_weight/Days.at(date_add_days(date(), 0 - n))/kg).filter(|k| k > 0).count())
            float trend (hidden=true, mutable=false) = $(weighed > 0 ? /body_weight/Back.filter(|n| n < 7).map(|n| /body_weight/Days.at(date_add_days(date(), 0 - n))/kg).filter(|k| k > 0).avg() : "")
            int weighed_before (hidden=true, mutable=false) = $(/body_weight/Back.filter(|n| n >= 14).map(|n| /body_weight/Days.at(date_add_days(date(), 0 - n))/kg).filter(|k| k > 0).count())
            float trend_before (hidden=true, mutable=false) = $(weighed_before > 0 ? /body_weight/Back.filter(|n| n >= 14).map(|n| /body_weight/Days.at(date_add_days(date(), 0 - n))/kg).filter(|k| k > 0).avg() : "")
            // How far this weigh-in is from the trend: what the scale says on top of it today.
            float fluctuation (hidden=true, mutable=false) = $(kg > 0 && trend > 0 ? kg - trend : "")

            // What is usual for this eater: salt and carbohydrate over the days of the
            // fourteen before this one that have food logged, so a day nothing was logged on
            // does not count as a day of none.
            int fed_before (hidden=true, mutable=false) = $(/body_weight/has_food ? (/body_weight/Back.filter(|n| n < 14).map(|n| FOOD/Days.at(date_add_days(date(), -1 - n))/logged_calories).filter(|k| k > 0).count()) : 0)
            float salt_usual (hidden=true, mutable=false) = $(/body_weight/has_food ? (fed_before > 0 ? /body_weight/Back.filter(|n| n < 14).map(|n| FOOD/Days.at(date_add_days(date(), -1 - n))/totals/salt).filter(|g| g > 0).avg() : 0) : 0)
            float carbs_usual (hidden=true, mutable=false) = $(/body_weight/has_food ? (fed_before > 0 ? /body_weight/Back.filter(|n| n < 14).map(|n| FOOD/Days.at(date_add_days(date(), -1 - n))/totals/carbs).filter(|g| g > 0).avg() : 0) : 0)
            float carbs (hidden=true, mutable=false) = $(/body_weight/has_food ? (FOOD/Days.at(date())/totals/carbs) : 0)
            // The water this day's food holds against what is usual: negative after a lighter
            // day, and none on a day with nothing logged.
            float water_push (hidden=true, mutable=false) = $(kcal > 0 && fed_before > 0 ? /body_weight/salt_water * (salt - salt_usual) + /body_weight/carbs_water * (carbs - carbs_usual) : 0)
            // The water held at a morning weigh-in: yesterday's food in full, and the day
            // before's at half, as it clears over a day or two. Today's food comes after the
            // scale, so it counts towards tomorrow's.
            float yesterday_push (hidden=true, mutable=false) = $(/body_weight/has_food ? (FOOD/Days.at(date_add_days(date(), -1))/logged_calories > 0 && fed_before > 0 ? /body_weight/salt_water * (FOOD/Days.at(date_add_days(date(), -1))/totals/salt - salt_usual) + /body_weight/carbs_water * (FOOD/Days.at(date_add_days(date(), -1))/totals/carbs - carbs_usual) : 0) : 0)
            float before_push (hidden=true, mutable=false) = $(/body_weight/has_food ? (FOOD/Days.at(date_add_days(date(), -2))/logged_calories > 0 && fed_before > 0 ? /body_weight/salt_water * (FOOD/Days.at(date_add_days(date(), -2))/totals/salt - salt_usual) + /body_weight/carbs_water * (FOOD/Days.at(date_add_days(date(), -2))/totals/carbs - carbs_usual) : 0) : 0)
            float water (hidden=true, mutable=false) = $(yesterday_push + 0.5 * before_push)

            // Food logged in the fourteen days up to this one, and its mean calories.
            int fed_days (hidden=true, mutable=false) = $(/body_weight/has_food ? (/body_weight/Back.filter(|n| n < 14).map(|n| FOOD/Days.at(date_add_days(date(), 0 - n))/logged_calories).filter(|k| k > 0).count()) : 0)
            float kcal_usual (hidden=true, mutable=false) = $(/body_weight/has_food ? (fed_days > 0 ? /body_weight/Back.filter(|n| n < 14).map(|n| FOOD/Days.at(date_add_days(date(), 0 - n))/logged_calories).filter(|k| k > 0).avg() : 0) : 0)
            // How much the trend moves in a day.
            float slope (hidden=true, mutable=false) = $(trend > 0 && trend_before > 0 ? (trend - trend_before) / 14 : "")
            // Maintenance: the calories that would hold weight, from this eater's own data -
            // what they ate on average, less what the trend's fall says was burned beyond it.
            // Empty until the weigh-ins reach back fourteen days and food is logged on at
            // least ten of them.
            float maintenance (hidden=true, mutable=false) = $(trend > 0 && trend_before > 0 && fed_days >= 10 ? kcal_usual - /body_weight/kcal_per_kg * slope : "")
            // Tomorrow morning's weight. A seven-day mean stands about three days behind a
            // weight that is moving, so the dry weight now is the trend carried three days
            // on; today's calories against maintenance move it one more, and the morning
            // holds today's food's water in full and yesterday's at half.
            float predicted (hidden=true, mutable=false) = $(maintenance > 0 && kcal > 0 ? trend + 3 * slope + (kcal - maintenance) / /body_weight/kcal_per_kg + water_push + 0.5 * yesterday_push : "")
        }

        // The 500 g brackets the weigh-ins fall in, counted from the lowest one: 0 is the
        // bracket of the lowest weigh-in. Forty brackets reach 20 kg above it, and the chart
        // draws only those up to the highest weigh-in.
        list Brackets (entry=int) {
            - 0
            - 1
            - 2
            - 3
            - 4
            - 5
            - 6
            - 7
            - 8
            - 9
            - 10
            - 11
            - 12
            - 13
            - 14
            - 15
            - 16
            - 17
            - 18
            - 19
            - 20
            - 21
            - 22
            - 23
            - 24
            - 25
            - 26
            - 27
            - 28
            - 29
            - 30
            - 31
            - 32
            - 33
            - 34
            - 35
            - 36
            - 37
            - 38
            - 39
        }
        // The lowest weigh-in rounded down to the half kilo, and the highest weigh-in. Only
        // days with a weigh-in count; the days between them are not filled in.
        float lowest (hidden=true, mutable=false) = $(/body_weight/Days.map(|d| d/kg).filter(|k| k > 0).count() > 0 ? (/body_weight/Days.map(|d| d/kg).filter(|k| k > 0).min() * 2 - (/body_weight/Days.map(|d| d/kg).filter(|k| k > 0).min() * 2) % 1) / 2 : "")
        float highest (hidden=true, mutable=false) = $(/body_weight/Days.map(|d| d/kg).filter(|k| k > 0).max())

        // The figures the summary at the top shows: the newest weigh-in of the last three
        // weeks, and the mean of the weigh-ins in the seven days up to today, a week ago and
        // four weeks ago, which say how far the trend has moved. They are worked out from the
        // weigh-ins themselves rather than read from a day's `trend`: a day out of the month on
        // view does not work its formulas out when read from elsewhere.
        // Empty where there is nothing to read yet.
        float latest (hidden=true, mutable=false) = $(/body_weight/Back.map(|n| /body_weight/Days.at(date_add_days(today(), 0 - n))/kg).filter(|k| k > 0).first())
        // How far the newest weigh-in is from the heaviest on record: weigh-in against
        // weigh-in, as the trend is an average, and set against one peak weigh-in it would
        // count that morning's water as weight lost. Negative is a loss.
        float since_heaviest (hidden=true, mutable=false) = $(/body_weight/latest > 0 && /body_weight/highest > 0 ? /body_weight/latest - /body_weight/highest : "")
        float trend_now (hidden=true, mutable=false) = $(/body_weight/Back.filter(|n| n < 7).map(|n| /body_weight/Days.at(date_add_days(today(), 0 - n))/kg).filter(|k| k > 0).count() > 0 ? /body_weight/Back.filter(|n| n < 7).map(|n| /body_weight/Days.at(date_add_days(today(), 0 - n))/kg).filter(|k| k > 0).avg() : "")
        float trend_week (hidden=true, mutable=false) = $(/body_weight/Back.filter(|n| n < 7).map(|n| /body_weight/Days.at(date_add_days(today(), -7 - n))/kg).filter(|k| k > 0).count() > 0 ? /body_weight/Back.filter(|n| n < 7).map(|n| /body_weight/Days.at(date_add_days(today(), -7 - n))/kg).filter(|k| k > 0).avg() : "")
        float trend_month (hidden=true, mutable=false) = $(/body_weight/Back.filter(|n| n < 7).map(|n| /body_weight/Days.at(date_add_days(today(), -28 - n))/kg).filter(|k| k > 0).count() > 0 ? /body_weight/Back.filter(|n| n < 7).map(|n| /body_weight/Days.at(date_add_days(today(), -28 - n))/kg).filter(|k| k > 0).avg() : "")

        // A tile of the summary, and a card for each part of the page below it, as the
        // project trackers' Stats tab draws them.
        div StatTile (margin=0, padding=14, alignment="near", border-radius=12, shadow="soft", background-color=$(theme/surface)) { }
        div StatCard (layout="vertical", spacing=6, padding=16, border-radius=12, shadow="soft", background-color=$(theme/surface)) { }
    }

    // Charts are drawn inside the cards, which are frame enough.
    context theme {
        - chart {
            - frame = "none"
        }
    }

    // Where the weight stands: the newest weigh-in, the trend, and how far the trend has moved.
    // Plain figures, not coloured up or down - the page records and does not grade.
    div (layout="flow", min-width=140px, spacing=12) {
        <StatTile> {
            float latest_kg (label="last weigh-in", suffix=" kg", precision=1, font-size=26px, hidden=$(!(latest_kg > 0)), mutable=false) = $(/body_weight/latest)
        }
        <StatTile> (hidden=$(!(/body_weight/latest > 0 && /body_weight/highest > 0))) {
            float since_heaviest_kg (label="since the heaviest", suffix=" kg", precision=1, font-size=26px, hover-text=$("The last weigh-in less the heaviest on record, " + /body_weight/highest + " kg"), hidden=$(!(/body_weight/latest > 0 && /body_weight/highest > 0)), mutable=false) = $(/body_weight/since_heaviest)
        }
        <StatTile> {
            float trend_kg (label="trend (dry weight)", suffix=" kg", precision=1, font-size=26px, hidden=$(!(trend_kg > 0)), mutable=false) = $(/body_weight/trend_now)
        }
        <StatTile> (hidden=$(!(/body_weight/trend_now > 0 && /body_weight/trend_week > 0))) {
            float week_change (label="trend over 7 days", suffix=" kg", precision=1, font-size=26px, hidden=$(!(/body_weight/trend_now > 0 && /body_weight/trend_week > 0)), mutable=false) = $(/body_weight/trend_now > 0 && /body_weight/trend_week > 0 ? /body_weight/trend_now - /body_weight/trend_week : "")
        }
        <StatTile> (hidden=$(!(/body_weight/trend_now > 0 && /body_weight/trend_month > 0))) {
            float month_change (label="trend over 4 weeks", suffix=" kg", precision=1, font-size=26px, hidden=$(!(/body_weight/trend_now > 0 && /body_weight/trend_month > 0)), mutable=false) = $(/body_weight/trend_now > 0 && /body_weight/trend_month > 0 ? /body_weight/trend_now - /body_weight/trend_month : "")
        }
    }

    // The month of weigh-ins. A card is an unnamed wrapper, so the calendar is still
    // `body_weight/Days` and the month still `body_weight/showing`.
    text days_header (markdown=true) = "### <icon=calendar-days> Days (golden)"
    <StatCard> {
        date showing (label="Month of", mutable="guarded") = $(today())
        div (layout="horizontal", spacing=8) {
            button previous (label="‹ Previous") {
                on click {
                    set (path="../showing") = $(date_add_days(../showing, -day_of_month(../showing)))
                }
            }
            button current (label="This month") {
                on click {
                    set (path="../showing") = $(today())
                }
            }
            button next (label="Next ›") {
                on click {
                    set (path="../showing") = $(date_add_days(../showing, 32 - day_of_month(../showing)))
                }
            }
        }
        text legend (markdown=true, font-size=12px, font-color=$(theme/muted)) = "Each day: <color=#14b8a6 | the weigh-in in kg>, then <color=#f0603a | <icon=flame> calories eaten>, <color=#4A90E2 | <icon=beef> protein>, <color=#c77dd6 | <icon=candy> added sugar> and <color=#e2a24a | <icon=hexagon> salt> in grams. (golden)"
        calendar Days (entry=<Day>, period="month", at=$(../showing), view="month") {
            - 2026-06-01 {
                - kg = 0.5
            }
            - 2026-06-02 {
                - kg = 0.5
            }
            - 2026-06-03 {
                - kg = 0.5
            }
            - 2026-06-04 {
                - kg = 0.5
            }
            - 2026-06-05 {
                - kg = 0.5
            }
            - 2026-06-06 {
                - kg = 0.5
            }
            - 2026-06-07 {
                - kg = 0.5
            }
            - 2026-06-08 {
                - kg = 0.5
            }
            - 2026-06-09 {
                - kg = 0.5
            }
            - 2026-06-10 {
                - kg = 0.5
            }
            - 2026-06-11 {
                - kg = 0.5
            }
            - 2026-06-12 {
                - kg = 0.5
            }
            - 2026-06-13 {
                - kg = 0.5
            }
            - 2026-06-14 {
                - kg = 0.5
            }
            - 2026-06-15 {
                - kg = 0.5
            }
            - 2026-06-16 {
                - kg = 0.5
            }
            - 2026-06-17 {
                - kg = 0.5
            }
            - 2026-06-18 {
                - kg = 0.5
            }
            - 2026-06-19 {
                - kg = 0.5
            }
            - 2026-06-20 {
                - kg = 0.5
            }
            - 2026-06-21 {
                - kg = 0.5
            }
            - 2026-06-22 {
                - kg = 0.5
            }
            - 2026-06-23 {
                - kg = 0.5
            }
            - 2026-06-24 {
                - kg = 0.5
            }
            - 2026-06-25 {
                - kg = 0.5
            }
            - 2026-06-26 {
                - kg = 0.5
            }
            - 2026-06-27 {
                - kg = 0.5
            }
            - 2026-06-28 {
                - kg = 0.5
            }
            - 2026-06-29 {
                - kg = 0.5
            }
            - 2026-06-30 {
                - kg = 0.5
            }
        }
    }

    // Estimates for one day, today unless another is picked: rules of thumb from the
    // weigh-ins and the food logged, to tell a passing swing from a real change.
    text estimates_header (markdown=true) = "### <icon=calculator> Estimates (golden)"
    <StatCard> Estimates {
        text about (markdown=true, font-size=13px, font-color=$(theme/muted)) = "Rules of thumb, not measurements: the trend is the mean of the last seven days' weigh-ins, the water is what yesterday's salt and carbs hold against what is usual, and the next morning's figure, from the day's food, appears once there are fourteen days of weigh-ins and food. (golden)"
        date on (label="For", mutable="guarded") = $(today())
        div (layout="flow", min-width=130px, spacing=12) {
            float weight (label="Weight", suffix=" kg", precision=1, layout="vertical", font-size=20px, hidden=$(!(weight > 0)), mutable=false) = $(/body_weight/Days.at(../on)/kg)
            float trend (label="Trend (dry weight)", suffix=" kg", precision=1, layout="vertical", font-size=20px, hidden=$(!(trend > 0)), mutable=false) = $(/body_weight/Days.at(../on)/trend)
            float fluctuation (label="Above the trend", suffix=" kg", precision=1, layout="vertical", font-size=20px, hidden=$(!(../weight > 0 && ../trend > 0)), mutable=false) = $(/body_weight/Days.at(../on)/fluctuation)
            float water (label="Water from food", suffix=" kg", precision=1, layout="vertical", font-size=20px, hidden=$(!/body_weight/has_food), mutable=false) = $(/body_weight/Days.at(../on)/water)
            float maintenance (label="Maintenance", suffix=" kcal", precision=0, layout="vertical", font-size=20px, hidden=$(!(maintenance > 0)), mutable=false) = $(/body_weight/Days.at(../on)/maintenance)
            float tomorrow (label="Next morning", suffix=" kg", precision=1, layout="vertical", font-size=20px, hidden=$(!(tomorrow > 0)), mutable=false) = $(/body_weight/Days.at(../on)/predicted)
        }
    }

    // The weigh-ins, the trend, the prediction and the water estimate. The weigh-ins swing from
    // day to day, so each line is drawn as its points with a smooth curve fitted through them,
    // which follows where they tend rather than every swing.
    text trend_header (markdown=true) = "### <icon=trending-down> Weight and trend (golden)"
    <StatCard> {
        chart trend (height=280px, width=100%, curve="trend", smoothing=0.4) {
            plot kg (label="Weight, kg", color="#4A90E2", source="/body_weight/Days", x=$(|d| d/day), y=$(|d| d/kg))
            // The trend is drawn on the days weighed, as the weigh-ins are.
            plot dry (label="Trend (dry weight)", color="#94a3b8", source="/body_weight/Days", x=$(|d| d/day), y=$(|d| d/kg > 0 ? d/trend : ""))
            // Each day's prediction is drawn on the morning it was for, so it stands beside the
            // weigh-in it guessed.
            plot next (label="Predicted", color="#e2a24a", source="/body_weight/Days", x=$(|d| date_add_days(d/day, 1)), y=$(|d| d/predicted))
            // The water estimate is in kilograms, so it shares this axis, drawn on top of the
            // trend rather than on a line of its own near zero: the gap between the grey trend
            // and this line is the water the food is thought to hold on that morning.
            plot wet (label="Dry + water", color="#2bb3a3", source="/body_weight/Days", x=$(|d| d/day), y=$(|d| d/kg > 0 && d/trend > 0 ? d/trend + d/water : ""))
        }
        text trend_about (markdown=true, font-size=12px, font-color=$(theme/muted)) = "**Dry + water** is the trend plus the water yesterday's salt and carbs are thought to hold: what the scale would read if that were all that moved it. The gap between it and the weigh-ins is what the estimate does not explain - food still in the gut, what was not logged, the time of weighing, the scale itself. (golden)"
    }

    // Calories and salt, over the same days as the chart above. They are in other units, and
    // a chart has one y-axis, so each has a chart of its own rather than a rescaled line. A
    // day with no food logged is left out, not drawn as zero.
    text food_about (markdown=true, hidden=$(!/body_weight/has_food)) = "### <icon=utensils> Calories and salt (golden)"
    <StatCard> (hidden=$(!/body_weight/has_food)) {
        chart kcal (height=160px, width=100%) {
            plot kcal (label="Calories, kcal", color="#94a3b8", source="/body_weight/Days", x=$(|d| d/day), y=$(|d| d/kcal > 0 ? d/kcal : ""))
        }
        chart salt (height=140px, width=100%) {
            plot salt (label="Salt, g", color="#e2a24a", source="/body_weight/Days", x=$(|d| d/day), y=$(|d| d/kcal > 0 ? d/salt : ""))
        }
    }

    // How many days were spent in each 500 g bracket, from the weigh-ins alone; each bar is
    // labelled with its bracket's lower bound. With no limit, the bars are drawn as the days
    // themselves, on an axis that counts them.
    text brackets_about (markdown=true) = "### <icon=chart-column> Days in each 500 g bracket (golden)"
    <StatCard> {
        chart brackets (kind="bar", height=240px, width=100%) {
            plot days (source=$(/body_weight/Brackets.filter(|n| /body_weight/lowest + n * 0.5 <= /body_weight/highest)), label=$(|n| /body_weight/lowest + n * 0.5 + " kg"), color="#4A90E2", amount=$(|n| /body_weight/Days.filter(|d| d/kg >= /body_weight/lowest + n * 0.5 && d/kg < /body_weight/lowest + n * 0.5 + 0.5).count()), suffix=" d")
        }
        text brackets_note (markdown=true, font-size=12px, font-color=$(theme/muted)) = "Days weighed, not days lived: the days between two weigh-ins are not counted. (golden)"
    }
}

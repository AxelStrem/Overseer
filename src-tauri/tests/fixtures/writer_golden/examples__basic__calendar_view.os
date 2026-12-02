tab food (label="Food", mutable=true) {
    int target (label="Target, kcal") = 2001

    div (hidden=true) {
        div Day {
            int kcal (label="Calories") = 0
            string note (label="Note") = ""
        }
        <Day> HeatDay (background-color=$(kcal == 0 ? "" : kcal > ../../target ? "#e5534b" : "#30a14e")) {
            context theme {
                - backdrop (base=none) {
                    - mark {
                        - kind = "icon"
                        - source = $(note != "" ? "star" : "")
                        - color = "#ffffff"
                        - size = "80%"
                    }
                }
            }
        }
    }

    date selected (label="Day", mutable="guarded") = $(today())

    calendar Days (entry=<Day>, period="day", at=$(../selected), view="day") {
        - 2025-06-16 {
            - kcal = 1
            - note = " (golden)"
        }
        - 2025-06-17 {
            - kcal = 1
            - note = " (golden)"
        }
        - 2025-06-18 {
            - kcal = 1
            - note = " (golden)"
        }
        - 2025-06-19 {
            - kcal = 1
            - note = " (golden)"
        }
        - 2025-06-20 {
            - kcal = 1
            - note = " (golden)"
        }
        - 2025-06-21 {
            - kcal = 1
            - note = " (golden)"
        }
        - 2025-06-22 {
            - kcal = 1
            - note = " (golden)"
        }
        - 2025-06-23 {
            - kcal = 1
            - note = " (golden)"
        }
        - 2025-06-24 {
            - kcal = 1
            - note = " (golden)"
        }
        - 2025-06-25 {
            - kcal = 1
            - note = " (golden)"
        }
        - 2025-06-26 {
            - kcal = 1
            - note = " (golden)"
        }
        - 2025-06-27 {
            - kcal = 1
            - note = " (golden)"
        }
        - 2025-06-28 {
            - kcal = 1
            - note = " (golden)"
        }
        - 2025-06-29 {
            - kcal = 1
            - note = " (golden)"
        }
        - 2025-06-30 {
            - kcal = 1
            - note = " (golden)"
        }
        - 2025-07-01 {
            - kcal = 1
            - note = " (golden)"
        }
        - 2025-07-02 {
            - kcal = 1
            - note = " (golden)"
        }
        - 2025-07-03 {
            - kcal = 1
            - note = " (golden)"
        }
        - 2025-07-04 {
            - kcal = 1
            - note = " (golden)"
        }
        - 2025-07-05 {
            - kcal = 1
            - note = " (golden)"
        }
        - 2025-07-06 {
            - kcal = 1
            - note = " (golden)"
        }
        - 2025-07-07 {
            - kcal = 1
            - note = " (golden)"
        }
        - 2025-07-08 {
            - kcal = 1
            - note = " (golden)"
        }
        - 2025-07-09 {
            - kcal = 1
            - note = " (golden)"
        }
        - 2025-07-10 {
            - kcal = 1
            - note = " (golden)"
        }
        - 2025-07-11 {
            - kcal = 1
            - note = " (golden)"
        }
        - 2025-07-12 {
            - kcal = 1
            - note = " (golden)"
        }
        - 2025-07-13 {
            - kcal = 1
            - note = " (golden)"
        }
        - 2025-07-14 {
            - kcal = 1
            - note = " (golden)"
        }
        - 2025-07-15 {
            - kcal = 1
            - note = " (golden)"
        }
        - 2025-07-16 {
            - kcal = 1
            - note = " (golden)"
        }
        - 2025-07-17 {
            - kcal = 1
            - note = " (golden)"
        }
        - 2025-07-18 {
            - kcal = 1
            - note = " (golden)"
        }
        - 2025-07-19 {
            - kcal = 1
            - note = " (golden)"
        }
        - 2025-07-20 {
            - kcal = 1
            - note = " (golden)"
        }
        - 2025-07-21 {
            - kcal = 1
            - note = " (golden)"
        }
        - 2025-07-22 {
            - kcal = 1
            - note = " (golden)"
        }
        - 2025-07-23 {
            - kcal = 1
            - note = " (golden)"
        }
        - 2025-07-24 {
            - kcal = 1
            - note = " (golden)"
        }
        - 2025-07-25 {
            - kcal = 1
            - note = " (golden)"
        }
        - 2025-07-26 {
            - kcal = 1
            - note = " (golden)"
        }
        - 2025-07-27 {
            - kcal = 1
            - note = " (golden)"
        }
        - 2025-07-28 {
            - kcal = 1
            - note = " (golden)"
        }
        - 2025-07-29 {
            - kcal = 1
            - note = " (golden)"
        }
        - 2025-07-30 {
            - kcal = 1
            - note = " (golden)"
        }
        - 2025-07-31 {
            - kcal = 1
            - note = " (golden)"
        }
        - 2025-08-01 {
            - kcal = 1
            - note = " (golden)"
        }
        - 2025-08-02 {
            - kcal = 1
            - note = " (golden)"
        }
        - 2025-08-03 {
            - kcal = 1
            - note = " (golden)"
        }
        - 2025-08-04 {
            - kcal = 1
            - note = " (golden)"
        }
        - 2025-08-05 {
            - kcal = 1
            - note = " (golden)"
        }
        - 2025-08-06 {
            - kcal = 1
            - note = " (golden)"
        }
        - 2025-08-07 {
            - kcal = 1
            - note = " (golden)"
        }
        - 2025-08-08 {
            - kcal = 1
            - note = " (golden)"
        }
        - 2025-08-09 {
            - kcal = 1
            - note = " (golden)"
        }
        - 2025-08-10 {
            - kcal = 1
            - note = " (golden)"
        }
        - 2025-08-11 {
            - kcal = 1
            - note = " (golden)"
        }
        - 2025-08-12 {
            - kcal = 1
            - note = " (golden)"
        }
        - 2025-08-13 {
            - kcal = 1
            - note = " (golden)"
        }
        - 2025-08-14 {
            - kcal = 1
            - note = " (golden)"
        }
        - 2025-08-15 {
            - kcal = 1
            - note = " (golden)"
        }
        - 2025-08-16 {
            - kcal = 1
            - note = " (golden)"
        }
        - 2025-08-17 {
            - kcal = 1
            - note = " (golden)"
        }
        - 2025-08-18 {
            - kcal = 1
            - note = " (golden)"
        }
        - 2025-08-19 {
            - kcal = 1
            - note = " (golden)"
        }
        - 2025-08-20 {
            - kcal = 1
            - note = " (golden)"
        }
        - 2025-08-21 {
            - kcal = 1
            - note = " (golden)"
        }
        - 2025-08-22 {
            - kcal = 1
            - note = " (golden)"
        }
        - 2025-08-23 {
            - kcal = 1
            - note = " (golden)"
        }
        - 2025-08-24 {
            - kcal = 1
            - note = " (golden)"
        }
        - 2025-08-25 {
            - kcal = 1
            - note = " (golden)"
        }
        - 2025-08-26 {
            - kcal = 1
            - note = " (golden)"
        }
        - 2025-08-27 {
            - kcal = 1
            - note = " (golden)"
        }
        - 2025-08-28 {
            - kcal = 1
            - note = " (golden)"
        }
        - 2025-08-29 {
            - kcal = 1
            - note = " (golden)"
        }
        - 2025-08-30 {
            - kcal = 1
            - note = " (golden)"
        }
        - 2025-08-31 {
            - kcal = 1
            - note = " (golden)"
        }
        - 2025-09-01 {
            - kcal = 1
            - note = " (golden)"
        }
        - 2025-09-02 {
            - kcal = 1
            - note = " (golden)"
        }
        - 2025-09-03 {
            - kcal = 1
            - note = " (golden)"
        }
        - 2025-09-04 {
            - kcal = 1
            - note = " (golden)"
        }
        - 2025-09-05 {
            - kcal = 1
            - note = " (golden)"
        }
        - 2025-09-06 {
            - kcal = 1
            - note = " (golden)"
        }
        - 2025-09-07 {
            - kcal = 1
            - note = " (golden)"
        }
        - 2025-09-08 {
            - kcal = 1
            - note = " (golden)"
        }
        - 2025-09-09 {
            - kcal = 1
            - note = " (golden)"
        }
        - 2025-09-10 {
            - kcal = 1
            - note = " (golden)"
        }
        - 2025-09-11 {
            - kcal = 1
            - note = " (golden)"
        }
        - 2025-09-12 {
            - kcal = 1
            - note = " (golden)"
        }
        - 2025-09-13 {
            - kcal = 1
            - note = " (golden)"
        }
        - 2025-09-14 {
            - kcal = 1
            - note = " (golden)"
        }
        - 2025-09-15 {
            - kcal = 1
            - note = " (golden)"
        }
        - 2025-09-16 {
            - kcal = 1
            - note = " (golden)"
        }
        - 2025-09-17 {
            - kcal = 1
            - note = " (golden)"
        }
        - 2025-09-18 {
            - kcal = 1
            - note = " (golden)"
        }
        - 2025-09-19 {
            - kcal = 1
            - note = " (golden)"
        }
        - 2025-09-20 {
            - kcal = 1
            - note = " (golden)"
        }
        - 2025-09-21 {
            - kcal = 1
            - note = " (golden)"
        }
        - 2025-09-22 {
            - kcal = 1
            - note = " (golden)"
        }
        - 2025-09-23 {
            - kcal = 1
            - note = " (golden)"
        }
        - 2025-09-24 {
            - kcal = 1
            - note = " (golden)"
        }
        - 2025-09-25 {
            - kcal = 1
            - note = " (golden)"
        }
        - 2025-09-26 {
            - kcal = 1
            - note = " (golden)"
        }
        - 2025-09-27 {
            - kcal = 1
            - note = " (golden)"
        }
        - 2025-09-28 {
            - kcal = 1
            - note = " (golden)"
        }
        - 2025-09-29 {
            - kcal = 1
            - note = " (golden)"
        }
        - 2025-09-30 {
            - kcal = 1
            - note = " (golden)"
        }
        - 2025-10-01 {
            - kcal = 1
            - note = " (golden)"
        }
        - 2025-10-02 {
            - kcal = 1
            - note = " (golden)"
        }
        - 2025-10-03 {
            - kcal = 1
            - note = " (golden)"
        }
        - 2025-10-04 {
            - kcal = 1
            - note = " (golden)"
        }
        - 2025-10-05 {
            - kcal = 1
            - note = " (golden)"
        }
        - 2025-10-06 {
            - kcal = 1
            - note = " (golden)"
        }
        - 2025-10-07 {
            - kcal = 1
            - note = " (golden)"
        }
        - 2025-10-08 {
            - kcal = 1
            - note = " (golden)"
        }
        - 2025-10-09 {
            - kcal = 1
            - note = " (golden)"
        }
        - 2025-10-10 {
            - kcal = 1
            - note = " (golden)"
        }
        - 2025-10-11 {
            - kcal = 1
            - note = " (golden)"
        }
        - 2025-10-12 {
            - kcal = 1
            - note = " (golden)"
        }
        - 2025-10-13 {
            - kcal = 1
            - note = " (golden)"
        }
        - 2025-10-14 {
            - kcal = 1
            - note = " (golden)"
        }
        - 2025-10-15 {
            - kcal = 1
            - note = " (golden)"
        }
        - 2025-10-16 {
            - kcal = 1
            - note = " (golden)"
        }
        - 2025-10-17 {
            - kcal = 1
            - note = " (golden)"
        }
        - 2025-10-18 {
            - kcal = 1
            - note = " (golden)"
        }
        - 2025-10-19 {
            - kcal = 1
            - note = " (golden)"
        }
        - 2025-10-20 {
            - kcal = 1
            - note = " (golden)"
        }
        - 2025-10-21 {
            - kcal = 1
            - note = " (golden)"
        }
        - 2025-10-22 {
            - kcal = 1
            - note = " (golden)"
        }
        - 2025-10-23 {
            - kcal = 1
            - note = " (golden)"
        }
        - 2025-10-24 {
            - kcal = 1
            - note = " (golden)"
        }
        - 2025-10-25 {
            - kcal = 1
            - note = " (golden)"
        }
        - 2025-10-26 {
            - kcal = 1
            - note = " (golden)"
        }
        - 2025-10-27 {
            - kcal = 1
            - note = " (golden)"
        }
        - 2025-10-28 {
            - kcal = 1
            - note = " (golden)"
        }
        - 2025-10-29 {
            - kcal = 1
            - note = " (golden)"
        }
        - 2025-10-30 {
            - kcal = 1
            - note = " (golden)"
        }
        - 2025-10-31 {
            - kcal = 1
            - note = " (golden)"
        }
        - 2025-11-01 {
            - kcal = 1
            - note = " (golden)"
        }
        - 2025-11-02 {
            - kcal = 1
            - note = " (golden)"
        }
        - 2025-11-03 {
            - kcal = 1
            - note = " (golden)"
        }
        - 2025-11-04 {
            - kcal = 1
            - note = " (golden)"
        }
        - 2025-11-05 {
            - kcal = 1
            - note = " (golden)"
        }
        - 2025-11-06 {
            - kcal = 1
            - note = " (golden)"
        }
        - 2025-11-07 {
            - kcal = 1
            - note = " (golden)"
        }
        - 2025-11-08 {
            - kcal = 1
            - note = " (golden)"
        }
        - 2025-11-09 {
            - kcal = 1
            - note = " (golden)"
        }
        - 2025-11-10 {
            - kcal = 1
            - note = " (golden)"
        }
        - 2025-11-11 {
            - kcal = 1
            - note = " (golden)"
        }
        - 2025-11-12 {
            - kcal = 1
            - note = " (golden)"
        }
        - 2025-11-13 {
            - kcal = 1
            - note = " (golden)"
        }
        - 2025-11-14 {
            - kcal = 1
            - note = " (golden)"
        }
        - 2025-11-15 {
            - kcal = 1
            - note = " (golden)"
        }
        - 2025-11-16 {
            - kcal = 1
            - note = " (golden)"
        }
        - 2025-11-17 {
            - kcal = 1
            - note = " (golden)"
        }
        - 2025-11-18 {
            - kcal = 1
            - note = " (golden)"
        }
        - 2025-11-19 {
            - kcal = 1
            - note = " (golden)"
        }
        - 2025-11-20 {
            - kcal = 1
            - note = " (golden)"
        }
        - 2025-11-21 {
            - kcal = 1
            - note = " (golden)"
        }
        - 2025-11-22 {
            - kcal = 1
            - note = " (golden)"
        }
        - 2025-11-23 {
            - kcal = 1
            - note = " (golden)"
        }
        - 2025-11-24 {
            - kcal = 1
            - note = " (golden)"
        }
        - 2025-11-25 {
            - kcal = 1
            - note = " (golden)"
        }
        - 2025-11-26 {
            - kcal = 1
            - note = " (golden)"
        }
        - 2025-11-27 {
            - kcal = 1
            - note = " (golden)"
        }
        - 2025-11-28 {
            - kcal = 1
            - note = " (golden)"
        }
        - 2025-11-29 {
            - kcal = 1
            - note = " (golden)"
        }
        - 2025-11-30 {
            - kcal = 1
            - note = " (golden)"
        }
        - 2025-12-01 {
            - kcal = 1
            - note = " (golden)"
        }
        - 2025-12-02 {
            - kcal = 1
            - note = " (golden)"
        }
        - 2025-12-03 {
            - kcal = 1
            - note = " (golden)"
        }
        - 2025-12-04 {
            - kcal = 1
            - note = " (golden)"
        }
        - 2025-12-05 {
            - kcal = 1
            - note = " (golden)"
        }
        - 2025-12-06 {
            - kcal = 1
            - note = " (golden)"
        }
        - 2025-12-07 {
            - kcal = 1
            - note = " (golden)"
        }
        - 2025-12-08 {
            - kcal = 1
            - note = " (golden)"
        }
        - 2025-12-09 {
            - kcal = 1
            - note = " (golden)"
        }
        - 2025-12-10 {
            - kcal = 1
            - note = " (golden)"
        }
        - 2025-12-11 {
            - kcal = 1
            - note = " (golden)"
        }
        - 2025-12-12 {
            - kcal = 1
            - note = " (golden)"
        }
        - 2025-12-13 {
            - kcal = 1
            - note = " (golden)"
        }
        - 2025-12-14 {
            - kcal = 1
            - note = " (golden)"
        }
        - 2025-12-15 {
            - kcal = 1
            - note = " (golden)"
        }
        - 2025-12-16 {
            - kcal = 1
            - note = " (golden)"
        }
        - 2025-12-17 {
            - kcal = 1
            - note = " (golden)"
        }
        - 2025-12-18 {
            - kcal = 1
            - note = " (golden)"
        }
        - 2025-12-19 {
            - kcal = 1
            - note = " (golden)"
        }
        - 2025-12-20 {
            - kcal = 1
            - note = " (golden)"
        }
        - 2025-12-21 {
            - kcal = 1
            - note = " (golden)"
        }
        - 2025-12-22 {
            - kcal = 1
            - note = " (golden)"
        }
        - 2025-12-23 {
            - kcal = 1
            - note = " (golden)"
        }
        - 2025-12-24 {
            - kcal = 1
            - note = " (golden)"
        }
        - 2025-12-25 {
            - kcal = 1
            - note = " (golden)"
        }
        - 2025-12-26 {
            - kcal = 1
            - note = " (golden)"
        }
        - 2025-12-27 {
            - kcal = 1
            - note = " (golden)"
        }
        - 2025-12-28 {
            - kcal = 1
            - note = " (golden)"
        }
        - 2025-12-29 {
            - kcal = 1
            - note = " (golden)"
        }
        - 2025-12-30 {
            - kcal = 1
            - note = " (golden)"
        }
        - 2025-12-31 {
            - kcal = 1
            - note = " (golden)"
        }
        - 2026-01-01 {
            - kcal = 1
            - note = " (golden)"
        }
        - 2026-01-02 {
            - kcal = 1
            - note = " (golden)"
        }
        - 2026-01-03 {
            - kcal = 1
            - note = " (golden)"
        }
        - 2026-01-04 {
            - kcal = 1
            - note = " (golden)"
        }
        - 2026-01-05 {
            - kcal = 1
            - note = " (golden)"
        }
        - 2026-01-06 {
            - kcal = 1
            - note = " (golden)"
        }
        - 2026-01-07 {
            - kcal = 1
            - note = " (golden)"
        }
        - 2026-01-08 {
            - kcal = 1
            - note = " (golden)"
        }
        - 2026-01-09 {
            - kcal = 1
            - note = " (golden)"
        }
        - 2026-01-10 {
            - kcal = 1
            - note = " (golden)"
        }
        - 2026-01-11 {
            - kcal = 1
            - note = " (golden)"
        }
        - 2026-01-12 {
            - kcal = 1
            - note = " (golden)"
        }
        - 2026-01-13 {
            - kcal = 1
            - note = " (golden)"
        }
        - 2026-01-14 {
            - kcal = 1
            - note = " (golden)"
        }
        - 2026-01-15 {
            - kcal = 1
            - note = " (golden)"
        }
        - 2026-01-16 {
            - kcal = 1
            - note = " (golden)"
        }
        - 2026-01-17 {
            - kcal = 1
            - note = " (golden)"
        }
        - 2026-01-18 {
            - kcal = 1
            - note = " (golden)"
        }
        - 2026-01-19 {
            - kcal = 1
            - note = " (golden)"
        }
        - 2026-01-20 {
            - kcal = 1
            - note = " (golden)"
        }
        - 2026-01-21 {
            - kcal = 1
            - note = " (golden)"
        }
        - 2026-01-22 {
            - kcal = 1
            - note = " (golden)"
        }
        - 2026-01-23 {
            - kcal = 1
            - note = " (golden)"
        }
        - 2026-01-24 {
            - kcal = 1
            - note = " (golden)"
        }
        - 2026-01-25 {
            - kcal = 1
            - note = " (golden)"
        }
        - 2026-01-26 {
            - kcal = 1
            - note = " (golden)"
        }
        - 2026-01-27 {
            - kcal = 1
            - note = " (golden)"
        }
        - 2026-01-28 {
            - kcal = 1
            - note = " (golden)"
        }
        - 2026-01-29 {
            - kcal = 1
            - note = " (golden)"
        }
        - 2026-01-30 {
            - kcal = 1
            - note = " (golden)"
        }
        - 2026-01-31 {
            - kcal = 1
            - note = " (golden)"
        }
        - 2026-02-01 {
            - kcal = 1
            - note = " (golden)"
        }
        - 2026-02-02 {
            - kcal = 1
            - note = " (golden)"
        }
        - 2026-02-03 {
            - kcal = 1
            - note = " (golden)"
        }
        - 2026-02-04 {
            - kcal = 1
            - note = " (golden)"
        }
        - 2026-02-05 {
            - kcal = 1
            - note = " (golden)"
        }
        - 2026-02-06 {
            - kcal = 1
            - note = " (golden)"
        }
        - 2026-02-07 {
            - kcal = 1
            - note = " (golden)"
        }
        - 2026-02-08 {
            - kcal = 1
            - note = " (golden)"
        }
        - 2026-02-09 {
            - kcal = 1
            - note = " (golden)"
        }
        - 2026-02-10 {
            - kcal = 1
            - note = " (golden)"
        }
        - 2026-02-11 {
            - kcal = 1
            - note = " (golden)"
        }
        - 2026-02-12 {
            - kcal = 1
            - note = " (golden)"
        }
        - 2026-02-13 {
            - kcal = 1
            - note = " (golden)"
        }
        - 2026-02-14 {
            - kcal = 1
            - note = " (golden)"
        }
        - 2026-02-15 {
            - kcal = 1
            - note = " (golden)"
        }
        - 2026-02-16 {
            - kcal = 1
            - note = " (golden)"
        }
        - 2026-02-17 {
            - kcal = 1
            - note = " (golden)"
        }
        - 2026-02-18 {
            - kcal = 1
            - note = " (golden)"
        }
        - 2026-02-19 {
            - kcal = 1
            - note = " (golden)"
        }
        - 2026-02-20 {
            - kcal = 1
            - note = " (golden)"
        }
        - 2026-02-21 {
            - kcal = 1
            - note = " (golden)"
        }
        - 2026-02-22 {
            - kcal = 1
            - note = " (golden)"
        }
        - 2026-02-23 {
            - kcal = 1
            - note = " (golden)"
        }
        - 2026-02-24 {
            - kcal = 1
            - note = " (golden)"
        }
        - 2026-02-25 {
            - kcal = 1
            - note = " (golden)"
        }
        - 2026-02-26 {
            - kcal = 1
            - note = " (golden)"
        }
        - 2026-02-27 {
            - kcal = 1
            - note = " (golden)"
        }
        - 2026-02-28 {
            - kcal = 1
            - note = " (golden)"
        }
        - 2026-03-01 {
            - kcal = 1
            - note = " (golden)"
        }
        - 2026-03-02 {
            - kcal = 1
            - note = " (golden)"
        }
        - 2026-03-03 {
            - kcal = 1
            - note = " (golden)"
        }
        - 2026-03-04 {
            - kcal = 1
            - note = " (golden)"
        }
        - 2026-03-05 {
            - kcal = 1
            - note = " (golden)"
        }
        - 2026-03-06 {
            - kcal = 1
            - note = " (golden)"
        }
        - 2026-03-07 {
            - kcal = 1
            - note = " (golden)"
        }
        - 2026-03-08 {
            - kcal = 1
            - note = " (golden)"
        }
        - 2026-03-09 {
            - kcal = 1
            - note = " (golden)"
        }
        - 2026-03-10 {
            - kcal = 1
            - note = " (golden)"
        }
        - 2026-03-11 {
            - kcal = 1
            - note = " (golden)"
        }
        - 2026-03-12 {
            - kcal = 1
            - note = " (golden)"
        }
        - 2026-03-13 {
            - kcal = 1
            - note = " (golden)"
        }
        - 2026-03-14 {
            - kcal = 1
            - note = " (golden)"
        }
        - 2026-03-15 {
            - kcal = 1
            - note = " (golden)"
        }
        - 2026-03-16 {
            - kcal = 1
            - note = " (golden)"
        }
        - 2026-03-17 {
            - kcal = 1
            - note = " (golden)"
        }
        - 2026-03-18 {
            - kcal = 1
            - note = " (golden)"
        }
        - 2026-03-19 {
            - kcal = 1
            - note = " (golden)"
        }
        - 2026-03-20 {
            - kcal = 1
            - note = " (golden)"
        }
        - 2026-03-21 {
            - kcal = 1
            - note = " (golden)"
        }
        - 2026-03-22 {
            - kcal = 1
            - note = " (golden)"
        }
        - 2026-03-23 {
            - kcal = 1
            - note = " (golden)"
        }
        - 2026-03-24 {
            - kcal = 1
            - note = " (golden)"
        }
        - 2026-03-25 {
            - kcal = 1
            - note = " (golden)"
        }
        - 2026-03-26 {
            - kcal = 1
            - note = " (golden)"
        }
        - 2026-03-27 {
            - kcal = 1
            - note = " (golden)"
        }
        - 2026-03-28 {
            - kcal = 1
            - note = " (golden)"
        }
        - 2026-03-29 {
            - kcal = 1
            - note = " (golden)"
        }
        - 2026-03-30 {
            - kcal = 1
            - note = " (golden)"
        }
        - 2026-03-31 {
            - kcal = 1
            - note = " (golden)"
        }
        - 2026-04-01 {
            - kcal = 1
            - note = " (golden)"
        }
        - 2026-04-02 {
            - kcal = 1
            - note = " (golden)"
        }
        - 2026-04-03 {
            - kcal = 1
            - note = " (golden)"
        }
        - 2026-04-04 {
            - kcal = 1
            - note = " (golden)"
        }
        - 2026-04-05 {
            - kcal = 1
            - note = " (golden)"
        }
        - 2026-04-06 {
            - kcal = 1
            - note = " (golden)"
        }
        - 2026-04-07 {
            - kcal = 1
            - note = " (golden)"
        }
        - 2026-04-08 {
            - kcal = 1
            - note = " (golden)"
        }
        - 2026-04-09 {
            - kcal = 1
            - note = " (golden)"
        }
        - 2026-04-10 {
            - kcal = 1
            - note = " (golden)"
        }
        - 2026-04-11 {
            - kcal = 1
            - note = " (golden)"
        }
        - 2026-04-12 {
            - kcal = 1
            - note = " (golden)"
        }
        - 2026-04-13 {
            - kcal = 1
            - note = " (golden)"
        }
        - 2026-04-14 {
            - kcal = 1
            - note = " (golden)"
        }
        - 2026-04-15 {
            - kcal = 1
            - note = " (golden)"
        }
        - 2026-04-16 {
            - kcal = 1
            - note = " (golden)"
        }
        - 2026-04-17 {
            - kcal = 1
            - note = " (golden)"
        }
        - 2026-04-18 {
            - kcal = 1
            - note = " (golden)"
        }
        - 2026-04-19 {
            - kcal = 1
            - note = " (golden)"
        }
        - 2026-04-20 {
            - kcal = 1
            - note = " (golden)"
        }
        - 2026-04-21 {
            - kcal = 1
            - note = " (golden)"
        }
        - 2026-04-22 {
            - kcal = 1
            - note = " (golden)"
        }
        - 2026-04-23 {
            - kcal = 1
            - note = " (golden)"
        }
        - 2026-04-24 {
            - kcal = 1
            - note = " (golden)"
        }
        - 2026-04-25 {
            - kcal = 1
            - note = " (golden)"
        }
        - 2026-04-26 {
            - kcal = 1
            - note = " (golden)"
        }
        - 2026-04-27 {
            - kcal = 1
            - note = " (golden)"
        }
        - 2026-04-28 {
            - kcal = 1
            - note = " (golden)"
        }
        - 2026-04-29 {
            - kcal = 1
            - note = " (golden)"
        }
        - 2026-04-30 {
            - kcal = 1
            - note = " (golden)"
        }
        - 2026-05-01 {
            - kcal = 1
            - note = " (golden)"
        }
        - 2026-05-02 {
            - kcal = 1
            - note = " (golden)"
        }
        - 2026-05-03 {
            - kcal = 1
            - note = " (golden)"
        }
        - 2026-05-04 {
            - kcal = 1
            - note = " (golden)"
        }
        - 2026-05-05 {
            - kcal = 1
            - note = " (golden)"
        }
        - 2026-05-06 {
            - kcal = 1
            - note = " (golden)"
        }
        - 2026-05-07 {
            - kcal = 1
            - note = " (golden)"
        }
        - 2026-05-08 {
            - kcal = 1
            - note = " (golden)"
        }
        - 2026-05-09 {
            - kcal = 1
            - note = " (golden)"
        }
        - 2026-05-10 {
            - kcal = 1
            - note = " (golden)"
        }
        - 2026-05-11 {
            - kcal = 1
            - note = " (golden)"
        }
        - 2026-05-12 {
            - kcal = 1
            - note = " (golden)"
        }
        - 2026-05-13 {
            - kcal = 1
            - note = " (golden)"
        }
        - 2026-05-14 {
            - kcal = 1
            - note = " (golden)"
        }
        - 2026-05-15 {
            - kcal = 1
            - note = " (golden)"
        }
        - 2026-05-16 {
            - kcal = 1
            - note = " (golden)"
        }
        - 2026-05-17 {
            - kcal = 1
            - note = " (golden)"
        }
        - 2026-05-18 {
            - kcal = 1
            - note = " (golden)"
        }
        - 2026-05-19 {
            - kcal = 1
            - note = " (golden)"
        }
        - 2026-05-20 {
            - kcal = 1
            - note = " (golden)"
        }
        - 2026-05-21 {
            - kcal = 1
            - note = " (golden)"
        }
        - 2026-05-22 {
            - kcal = 1
            - note = " (golden)"
        }
        - 2026-05-23 {
            - kcal = 1
            - note = " (golden)"
        }
        - 2026-05-24 {
            - kcal = 1
            - note = " (golden)"
        }
        - 2026-05-25 {
            - kcal = 1
            - note = " (golden)"
        }
        - 2026-05-26 {
            - kcal = 1
            - note = " (golden)"
        }
        - 2026-05-27 {
            - kcal = 1
            - note = " (golden)"
        }
        - 2026-05-28 {
            - kcal = 1
            - note = " (golden)"
        }
        - 2026-05-29 {
            - kcal = 1
            - note = " (golden)"
        }
        - 2026-05-30 {
            - kcal = 1
            - note = " (golden)"
        }
        - 2026-05-31 {
            - kcal = 1
            - note = " (golden)"
        }
        - 2026-06-01 {
            - kcal = 1
            - note = " (golden)"
        }
        - 2026-06-02 {
            - kcal = 1
            - note = " (golden)"
        }
        - 2026-06-03 {
            - kcal = 1
            - note = " (golden)"
        }
        - 2026-06-04 {
            - kcal = 1
            - note = " (golden)"
        }
        - 2026-06-05 {
            - kcal = 1
            - note = " (golden)"
        }
        - 2026-06-06 {
            - kcal = 1
            - note = " (golden)"
        }
        - 2026-06-07 {
            - kcal = 1
            - note = " (golden)"
        }
        - 2026-06-08 {
            - kcal = 1
            - note = " (golden)"
        }
        - 2026-06-09 {
            - kcal = 1
            - note = " (golden)"
        }
        - 2026-06-10 {
            - kcal = 1
            - note = " (golden)"
        }
        - 2026-06-11 {
            - kcal = 1
            - note = " (golden)"
        }
        - 2026-06-12 {
            - kcal = 1
            - note = " (golden)"
        }
        - 2026-06-13 {
            - kcal = 1
            - note = " (golden)"
        }
        - 2026-06-14 {
            - kcal = 1
            - note = " (golden)"
        }
        - 2026-06-15 {
            - kcal = 1
            - note = " (golden)"
        }
        - 2026-11-03 {
            - kcal = 1850
        }
        - 2026-11-04 {
            - kcal = 2400
            - note = "birthday"
        }
        - 2026-11-05 {
            - kcal = 1990
        }
    }

    calendar Recent (of="../Days", from=$(date_add_days(../selected, -6)), to=$(../selected), view="agenda")

    calendar Year (of="../Days", entry=<HeatDay>, from=$(date_add_days(today(), -364)), to=$(today()), view="year")

    int week (label="Calories this week", mutable=false) = $(Recent.cells().sum(|d| d/kcal))
}

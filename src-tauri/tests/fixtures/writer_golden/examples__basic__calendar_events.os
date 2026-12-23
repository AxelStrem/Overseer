tab trips (label="Trips", mutable=true) {
    textbox find (placeholder="find", narrows="/trips/Trips", by="title") = ""

    div (hidden=true) {
        div Day {
            string note = ""
        }
        div Kind (layout="horizontal") {
            string tag = ""
            string color = "#6b7280"
        }
        div Trip (layout="horizontal", spacing=6, background-color=$(kind == "work" ? "#dbeafe" : "#fde68a")) {
            string title (label="", font-weight="bold", font-color="#1e293b", mutable=false) = ""
            date starts (hidden=true) = ""
            date ends (hidden=true) = ""
            enum kind (hidden=true, vocabulary="/trips/Kinds") = "rest"

            button more (label="<icon=info>") {
                on click {
                    toggle_fold (path="../details")
                }
            }
            div details (foldable=true, folded=true, float=true, layout="vertical") {
                string from (label="From", mutable=false) = $(../../starts)
                string to (label="To", mutable=false) = $(../../ends)
            }
        }
    }

    list Kinds (entry=<Kind>, key="tag", hidden=true) {
        - {
            - tag = "rest (golden)"
            - color = "#d97706 (golden)"
        }
        - {
            - tag = "golden"
        }
    }

    date showing (label="Month of", mutable="guarded") = "2026-12-02"

    div (layout="horizontal") {
        button previous (label="Previous month") {
            on click {
                set (path="../showing") = $(date_add_days(../showing, -day_of_month(../showing)))
            }
        }
        button next (label="Next month") {
            on click {
                set (path="../showing") = $(date_add_days(../showing, 32 - day_of_month(../showing)))
            }
        }
    }

    calendar Days (entry=<Day>, period="month", at=$(../showing), view="month", events="../Trips") {
        - 2026-12-01 {
            - note = " (golden)"
        }
        - 2026-12-02 {
            - note = " (golden)"
        }
        - 2026-12-03 {
            - note = " (golden)"
        }
        - 2026-12-04 {
            - note = " (golden)"
        }
        - 2026-12-05 {
            - note = " (golden)"
        }
        - 2026-12-06 {
            - note = " (golden)"
        }
        - 2026-12-07 {
            - note = " (golden)"
        }
        - 2026-12-08 {
            - note = " (golden)"
        }
        - 2026-12-09 {
            - note = " (golden)"
        }
        - 2026-12-10 {
            - note = " (golden)"
        }
        - 2026-12-11 {
            - note = " (golden)"
        }
        - 2026-12-12 {
            - note = " (golden)"
        }
        - 2026-12-13 {
            - note = " (golden)"
        }
        - 2026-12-14 {
            - note = " (golden)"
        }
        - 2026-12-15 {
            - note = " (golden)"
        }
        - 2026-12-16 {
            - note = " (golden)"
        }
        - 2026-12-17 {
            - note = " (golden)"
        }
        - 2026-12-18 {
            - note = " (golden)"
        }
        - 2026-12-19 {
            - note = " (golden)"
        }
        - 2026-12-20 {
            - note = " (golden)"
        }
        - 2026-12-21 {
            - note = " (golden)"
        }
        - 2026-12-22 {
            - note = " (golden)"
        }
        - 2026-12-23 {
            - note = " (golden)"
        }
        - 2026-12-24 {
            - note = " (golden)"
        }
        - 2026-12-25 {
            - note = " (golden)"
        }
        - 2026-12-26 {
            - note = " (golden)"
        }
        - 2026-12-27 {
            - note = " (golden)"
        }
        - 2026-12-28 {
            - note = " (golden)"
        }
        - 2026-12-29 {
            - note = " (golden)"
        }
        - 2026-12-30 {
            - note = " (golden)"
        }
        - 2026-12-31 {
            - note = " (golden)"
        }
    }

    list Trips (entry=<Trip>, key="title", start="starts", end="ends") {
        - {
            - title = "Conference (golden)"
            - starts = "2026-12-03"
            - ends = "2026-12-05"
            - kind = ""
        }
        - {
            - title = "Mountains (golden)"
            - starts = "2026-12-12"
            - ends = "2026-12-17"
            - kind = ""
        }
        - {
            - title = "Workshop (golden)"
            - starts = "2026-12-16"
            - ends = "2026-01-02"
            - kind = ""
        }
        - {
            - title = "Holidays (golden)"
            - starts = "2026-12-25"
            - ends = "2027-01-04"
            - kind = ""
        }
        - {
            - title = "golden"
        }
    }
}

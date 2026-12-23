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
            - tag = "work"
            - color = "#2563eb"
        }
        - {
            - tag = "rest"
            - color = "#d97706"
        }
    }

    date showing (label="Month of", mutable="guarded") = "2026-12-01"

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

    calendar Days (entry=<Day>, period="month", at=$(../showing), view="month", events="../Trips")

    list Trips (entry=<Trip>, key="title", start="starts", end="ends") {
        - {
            - title = "Coast"
            - starts = "2026-11-28"
            - ends = "2026-12-03"
        }
        - {
            - title = "Conference"
            - starts = "2026-12-02"
            - ends = "2026-12-04"
            - kind = "work"
        }
        - {
            - title = "Mountains"
            - starts = "2026-12-11"
            - ends = "2026-12-16"
        }
        - {
            - title = "Workshop"
            - starts = "2026-12-15"
            - kind = "work"
        }
        - {
            - title = "Holidays"
            - starts = "2026-12-24"
            - ends = "2027-01-03"
        }
    }
}

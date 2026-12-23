tab timeline (label="Timeline", mutable=true) {
    textbox find (placeholder="find", narrows="/timeline/Jams", by="title") = ""

    div (hidden=true) {
        div Kind (layout="horizontal") {
            string tag = ""
            string color = "#6b7280"
        }
        div Jam (layout="horizontal", spacing=6, background-color=$(kind == "game" ? "#dbeafe" : "#fde68a")) {
            string title (label="", font-weight="bold", font-color="#1e293b", mutable=false) = ""
            date starts (hidden=true) = ""
            date ends (hidden=true) = ""
            enum kind (hidden=true, vocabulary="/timeline/Kinds") = "game"
            int entrants (hidden=true) = 0

            button more (label="<icon=info>") {
                on click {
                    toggle_fold (path="../details")
                }
            }
            div details (foldable=true, folded=true, float=true, layout="vertical") {
                string from (label="From", mutable=false) = $(../../starts)
                string to (label="To", mutable=false) = $(../../ends)
                int joined (label="Entrants") = $(../../entrants)
            }

            on click {
                inc (path="./entrants")
            }
        }
    }

    list Kinds (entry=<Kind>, key="tag", hidden=true) {
        - {
            - tag = "game"
            - color = "#2563eb"
        }
        - {
            - tag = "art"
            - color = "#d97706"
        }
    }

    date showing (label="From", mutable="guarded") = "2026-12-01"

    list Jams (entry=<Jam>, key="title", view="timeline", start="starts", end="ends", from=$(../showing), to=$(date_add_days(../showing, 41))) {
        - {
            - title = "Winter Game Jam"
            - starts = "2026-11-27"
            - ends = "2026-12-07"
        }
        - {
            - title = "Pixel Week"
            - starts = "2026-12-03"
            - ends = "2026-12-10"
            - kind = "art"
        }
        - {
            - title = "One Day Jam"
            - starts = "2026-12-05"
        }
        - {
            - title = "Solstice Jam"
            - starts = "2026-12-12"
            - ends = "2026-12-21"
        }
        - {
            - title = "New Year Sketches"
            - starts = "2026-12-28"
            - ends = "2027-01-20"
            - kind = "art"
        }
    }

    div (layout="horizontal") {
        button back (label="Back a week") {
            on click {
                set (path="../showing") = $(date_add_days(../showing, -7))
            }
        }
        button next (label="On a week") {
            on click {
                set (path="../showing") = $(date_add_days(../showing, 7))
            }
        }
    }
}

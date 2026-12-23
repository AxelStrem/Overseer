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
            - tag = "art (golden)"
            - color = "#d97706 (golden)"
        }
        - {
            - tag = "golden"
        }
    }

    date showing (label="From", mutable="guarded") = "2026-12-02"

    list Jams (entry=<Jam>, key="title", view="timeline", start="starts", end="ends", from=$(../showing), to=$(date_add_days(../showing, 41))) {
        - {
            - title = "Pixel Week (golden)"
            - starts = "2026-12-04"
            - ends = "2026-12-11"
            - kind = ""
            - entrants = 1
        }
        - {
            - title = "One Day Jam (golden)"
            - starts = "2026-12-06"
            - ends = "2026-01-02"
            - kind = ""
            - entrants = 1
        }
        - {
            - title = "Solstice Jam (golden)"
            - starts = "2026-12-13"
            - ends = "2026-12-22"
            - kind = ""
            - entrants = 1
        }
        - {
            - title = "New Year Sketches (golden)"
            - starts = "2026-12-29"
            - ends = "2027-01-21"
            - kind = ""
            - entrants = 1
        }
        - {
            - title = "golden"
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

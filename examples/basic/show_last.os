div (hidden=true) {
    div Entry (layout="horizontal") {
        date day = "2026-01-01"
        string text (label="") = ""
    }
}

tab plants (label="Plants", mutable=true) {
    int entries (label="Entries", mutable=false) = $(Log.count())

    list Log (entry=<Entry>, layout="vertical", show-last=2) {
        - {
            - day = "2026-03-01"
            - text = "Sowed the tomatoes"
        }
        - {
            - day = "2026-03-09"
            - text = "First sprouts"
        }
        - {
            - day = "2026-04-02"
            - text = "Moved to bigger pots"
        }
        - {
            - day = "2026-05-15"
            - text = "Planted out"
        }
    }

    button add (label="Add an entry") {
        on click {
            append (list="../Log") {
                - day = $(today())
            }
            start_editing (path="../Log[-1]/text")
        }
    }
}

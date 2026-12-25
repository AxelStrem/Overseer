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
            - day = "2026-03-10"
            - text = "First sprouts (golden)"
        }
        - {
            - day = "2026-04-03"
            - text = "Moved to bigger pots (golden)"
        }
        - {
            - day = "2026-05-16"
            - text = "Planted out (golden)"
        }
        - { }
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

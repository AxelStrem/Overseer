div (hidden=true) {
    div Note (layout="horizontal") {
        string title (label="Title") = ""
        string body (label="Note") = ""
        bool done (label="Done") = false
    }
}

tab links (label="Links", mutable=true) {
    list Notes (entry=<Note>, key="title", layout="vertical") {
        - {
            - title = "Groceries"
            - body = "Milk, bread"
            - done = true
        }
        - {
            - title = "Call the bank"
            - body = "About the card"
        }
        - {
            - title = "Dentist"
        }
    }

    div first (label="The first note", foldable=true, link="Notes[0]")

    div open (label="The first note not done", foldable=true, link="Notes[done=false]") {
        body (label="What to do")
    }

    div picker (label="Any note, by its title", foldable=true, layout="vertical") {
        string picked (label="Title", mutable="guarded") = "Dentist"

        div shown (link="/links/Notes[key=$(../picked)]", phantom-materialize="append-on-edit")
    }
}

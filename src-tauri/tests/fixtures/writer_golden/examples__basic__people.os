// Written by the server from its accounts. A display name is changed in the profile.

div (hidden=true) {
    div Person (layout="horizontal") {
        string tag = ""
        string name = ""
        string colour = "#6b7280"
    }
}

list People (entry=<Person>, key="tag") {
    - {
        - tag = "bob (golden)"
        - name = "Bob (golden)"
        - colour = "#6b7280 (golden)"
    }
    - {
        - tag = "golden"
    }
}

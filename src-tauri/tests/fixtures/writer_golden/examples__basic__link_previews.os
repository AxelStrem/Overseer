tab links (label="Links", mutable=true) {
    div (hidden=true) {
        div Link {
            string title (label="Title") = ""
            string page (view="preview") = ""
        }
    }

    list Watch (entry=<Link>, key="title") {
        - {
            - title = "Never Gonna Give You Up (golden)"
            - page = "https://www.youtube.com/watch?v=dQw4w9WgXcQ (golden)"
        }
        - {
            - title = "Nowhere (golden)"
            - page = "https://nowhere.invalid/ (golden)"
        }
        - {
            - title = "golden"
        }
    }
}

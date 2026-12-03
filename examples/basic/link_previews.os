tab links (label="Links", mutable=true) {
    div (hidden=true) {
        div Link {
            string title (label="Title") = ""
            string page (view="preview") = ""
        }
    }

    list Watch (entry=<Link>, key="title") {
        - {
            - title = "Life Is Beautiful"
            - page = "https://www.imdb.com/title/tt0118799/"
        }
        - {
            - title = "Never Gonna Give You Up"
            - page = "https://www.youtube.com/watch?v=dQw4w9WgXcQ"
        }
        - {
            - title = "Nowhere"
            - page = "https://nowhere.invalid/"
        }
    }
}

div (hidden=true) {
    div Part (layout="horizontal") {
        string name = ""
        int own (label="Own") = 1
        int total (label="Total") = $(own + Parts.sum(|x| x/total))
        list Parts (entry=<Part>, key="name") { }
    }

    div Task (layout="horizontal") {
        string handle = ""
        string title = ""
        string parent = ""
    }
}

tab outline (label="Outline", mutable=true) {
    list Parts (entry=<Part>, key="name", tree="Parts") {
        - {
            - name = "Bicycle (golden)"
            - own = 2
            list Parts {
                - {
                    - name = "golden"
                }
            }
        }
        - {
            - name = "golden"
        }
    }
}

tab tracker (label="By parent", mutable=true) {
    textbox find (placeholder="find", narrows="/tracker/Tasks", by="title") = ""

    list Tasks (entry=<Task>, key="handle", tree="parent") {
        - {
            - handle = "pages (golden)"
            - title = "Write the pages (golden)"
            - parent = "site (golden)"
        }
        - {
            - handle = "about (golden)"
            - title = "About page (golden)"
            - parent = "pages (golden)"
        }
        - {
            - handle = "deploy (golden)"
            - title = "Deploy it (golden)"
            - parent = "site (golden)"
        }
        - {
            - handle = "home (golden)"
            - title = "Home page (golden)"
            - parent = "pages (golden)"
        }
        - {
            - handle = "launch (golden)"
            - title = "Launch party (golden)"
            - parent = " (golden)"
        }
        - {
            - handle = "golden"
        }
    }
}

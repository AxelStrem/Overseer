div (hidden=true) {
    div Template (layout="vertical", spacing=4) {
        string title (label="", font-size=18px, font-weight="bold", padding=0, margin=0) = ""
        text about (label="", font-size=14px, padding=0, margin=0) = ""
        string base (hidden=true) = ""
        string root (hidden=true) = ""
        div (layout="horizontal", alignment="center", mutable="guarded") {
            textbox path (placeholder="where it goes in my folder", width=100%) = ""
            button make (label="Make my own") {
                on click {
                    set (path="../said") = ""
                    call (name="new_document", into="../said") {
                        - path = $(../path)
                        - text = $("<" + ../base + "> " + ../root + " {\n}\n")
                    }
                }
            }
        }
        string said (label="", mutable="guarded", hidden=$(said == ""), font-size=12px) = ""
    }

    div Example (layout="vertical", spacing=4) {
        string title (label="", font-size=18px, font-weight="bold", padding=0, margin=0) = ""
        text about (label="", font-size=14px, padding=0, margin=0) = ""
        string source (hidden=true) = ""
        div (layout="horizontal", alignment="center", mutable="guarded") {
            textbox path (placeholder="where it goes in my folder", width=100%) = ""
            button copy (label="Make a copy") {
                on click {
                    set (path="../said") = ""
                    call (name="new_document", into="../said") {
                        - path = $(../path)
                        - from = $("library:" + ../source)
                    }
                }
            }
        }
        string said (label="", mutable="guarded", hidden=$(said == ""), font-size=12px) = ""
    }

    div RepoRow (layout="horizontal", spacing=4, margin=0, padding=0, border-style=none, hidden=$(n > shown)) {
        int n (hidden=true) = 0
        textbox name (placeholder="repository", width=30%) = ""
        textbox url (placeholder="the address git clone takes", width=66%) = ""
    }
}

tab gallery (label="Templates") {
    text (label="", font-size=14px) = "Examples are copied whole: the copy is yours to play and change, and the example stays as it was. (golden)"

    div tracker (layout="vertical", spacing=4) {
        string title (label="", font-size=18px, font-weight="bold", padding=0, margin=0) = "Project tracker (golden)"
        text about (label="", font-size=14px, padding=0, margin=0) = "The items of a project's work, its discussion, features and history, and a definition beside it: what the project is, its repositories and how its work is checked. Both are made in `projects/` in your folder. To have AgentLoop work it, share both with the loop's account afterwards. (golden)"
        div (layout="vertical", mutable="guarded", spacing=2) {
            textbox name (placeholder="the project's name", width=100%) = ""
            textbox file (placeholder=$(name != "" ? "file name: " + name : "file name"), width=100%) = ""
            list Repos (entry=<RepoRow>, key="n", layout="vertical", spacing=2, border-style=none, padding=0, margin=0) {
                - { - n = 3 }
                - { - n = 4 }
                - { - n = 5 }
                - { - n = 6 }
                - {
                    - n = "golden"
                }
            }
            int shown (hidden=true) = 2
            div (layout="horizontal") {
                button more (icon="plus", label="repository", hidden=$(shown >= Repos.count())) {
                    on click {
                        inc (path="../shown")
                    }
                }
            }
        }
        div (layout="horizontal") {
            button make (label="Make my own") {
                on click {
                    if (cond=$(../name == "")) {
                        refuse = "Name the project."
                    }
                    if (cond=$(../Repos.filter(|r| r/name == "" && r/url != "").count() > 0)) {
                        refuse = "Name each repository."
                    }
                    if (cond=$(../Repos.filter(|r| r/name != "" && ../Repos.filter(|o| o/name == r/name).count() > 1).count() > 0)) {
                        refuse = "Two repositories share a name."
                    }
                    set (path="../made") = ""
                    set (path="../said") = ""
                    call (name="new_document", into="../made") {
                        - path = $("projects/" + (../file != "" ? ../file : ../name) + ".project.os")
                        - text = $("<projects/project_definition.os/definition> definition {\n"
                            + (../Repos.filter(|r| r/name != "").count() == 0 ? "" : "    - Repos {\n"
                                + ../Repos.reduce("", |acc, r| acc + (r/name == "" ? "" : "        - {\n            - name = " + quoted(r/name)
                                    + (r/url == "" ? "" : "\n            - url = " + quoted(r/url)) + "\n        }\n"))
                                + "    }\n") + "}\n")
                        - open = false
                    }
                    call (name="new_document", into="../said") {
                        - path = $("projects/" + (../file != "" ? ../file : ../name) + ".os")
                        - text = $("<projects/project_template.os/project> project {\n    - definition (source=" + quoted((../file != "" ? ../file : ../name) + ".project.os/definition") + ", lazy=false)\n    - name = " + quoted(../name) + "\n    mount people (source=\"../../people.os/People\", hidden=true, lazy=false, mutable=false) { }\n}\n")
                    }
                }
            }
        }
        string made (label="Definition:", mutable="guarded", hidden=$(made == ""), font-size=12px) = " (golden)"
        string said (label="", mutable="guarded", hidden=$(said == ""), font-size=12px) = " (golden)"
    }

    div calories (layout="vertical", spacing=4) {
        string title (label="", font-size=18px, font-weight="bold", padding=0, margin=0) = "Calories (golden)"
        text about (label="", font-size=14px, padding=0, margin=0) = "Meals recorded as a food and how much of it, with everything else looked up in a food catalogue of your own: each day's totals, its Nutri-Score, and how much of the day's limits went. Two documents are made in one folder, the tracker and its `foods.os`. (golden)"
        div (layout="horizontal", alignment="center", mutable="guarded") {
            textbox folder (placeholder="folder in my folder: calories", width=100%) = ""
            button make (label="Make my own") {
                on click {
                    set (path="../made") = ""
                    set (path="../said") = ""
                    call (name="new_document", into="../made") {
                        - path = $((../folder != "" ? ../folder : "calories") + "/foods.os")
                        - text = "<calories/foods_template.os/food_catalog> food_catalog {\n}\n"
                        - open = false
                    }
                    call (name="new_document", into="../said") {
                        - path = $((../folder != "" ? ../folder : "calories") + "/calories.os")
                        - text = "<calories/calories_template.os/tracker_v2> tracker_v2 {\n}\n"
                    }
                }
            }
        }
        string made (label="Catalogue:", mutable="guarded", hidden=$(made == ""), font-size=12px) = " (golden)"
        string said (label="", mutable="guarded", hidden=$(said == ""), font-size=12px) = " (golden)"
    }

    list Templates (entry=<Template>, key="title", layout="vertical") {
        - {
            - title = "Body weight (golden)"
            - about = "One weigh-in a day on a month's calendar, with a trend that sees past the day's water and how far it has moved. Pointed at a calorie tracker, it reads the day's food too: the water salt and carbs hold, maintenance calories, and the next morning's weight. (golden)"
            - base = "body_weight/body_weight_template.os/body_weight (golden)"
            - root = "body_weight (golden)"
            - path = "body_weight.os"
            - said = " (golden)"
        }
        - {
            - title = "Bucket list (golden)"
            - about = "Things to do, see, read and play some day, on a board, with a tab that ranks the done ones two at a time. (golden)"
            - base = "bucket_lists/bucket_list_template.os/bucket (golden)"
            - root = "bucket (golden)"
            - path = "bucket_list.os"
            - said = " (golden)"
        }
        - {
            - title = "Calendar (golden)"
            - about = "Events on a month or a week, coloured by kinds of your own, with birthdays and weekly things that come round by themselves, the next two weeks day by day, and the year at a glance. A tap on an event opens it to change. (golden)"
            - base = "calendar/calendar_template.os/schedule (golden)"
            - root = "schedule (golden)"
            - path = "calendar.os"
            - said = " (golden)"
        }
        - {
            - title = "Notes (golden)"
            - about = "Small thoughts, ideas and links kept for later, on shelves, with an old one brought back to the top once a day. (golden)"
            - base = "notes/notes.os/notes (golden)"
            - root = "notes (golden)"
            - path = "notes.os"
            - said = " (golden)"
        }
        - {
            - title = "Shopping (golden)"
            - about = "A standing list of what to buy, narrowed to the shop you are in, with the shops each thing is sold at and a history of what was bought. A tap on a thing buys it. (golden)"
            - base = "shopping/shopping_template.os/shopping (golden)"
            - root = "shopping (golden)"
            - path = "shopping.os"
            - said = " (golden)"
        }
        - {
            - title = "Tasks (golden)"
            - about = "What there is to do, most urgent first, with priorities that climb each day a task waits, rules that bring recurring tasks due, and a history of what was done and what was not. (golden)"
            - base = "tasks/tasks_template.os/tasks (golden)"
            - root = "tasks (golden)"
            - path = "tasks.os"
            - said = " (golden)"
        }
        - {
            - title = "To-do list (golden)"
            - about = "A calm list of what to do: what is due today and what is overdue, what is coming up, and what can wait, sorted into lists of your own. A tick marks it done; one that repeats comes back on its next day. (golden)"
            - base = "todo/todo_template.os/todo (golden)"
            - root = "todo (golden)"
            - path = "todo.os"
            - said = " (golden)"
        }
        - {
            - title = "golden"
        }
    }

    text (label="", font-size=14px) = "Examples are copied whole: the copy is yours to play and change, and the example stays as it was."

    list Examples (entry=<Example>, key="title", layout="vertical") {
        - {
            - title = "Minesweeper (golden)"
            - about = "Clear a field of ten hidden mines, flagging where you think they are. (golden)"
            - source = "examples/games/minesweeper.os (golden)"
            - path = "examples/minesweeper.os"
            - said = " (golden)"
        }
        - {
            - title = "golden"
        }
    }
}

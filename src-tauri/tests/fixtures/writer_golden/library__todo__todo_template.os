tab todo (label="To-do", mutable=true) {
    context theme {
        - accent = "#7c3aed"
        - mono = $(font)
        - radius = "14px"
        - field {
            - value-frame = "none"
        }
        - chip {
            - size = "12px"
            - padding = "2px 9px"
        }
        - button {
            - hover = "lift"
        }
        - backdrop {
            - aurora {
                - kind = "gradient"
                - from = $(accent + "2e")
                - to = "transparent"
                - angle = 140
                - center = "22%"
                - motion = "drift"
                - period = "45s"
            }
            - dusk {
                - kind = "gradient"
                - from = $("#ec4899" + "1c")
                - to = "transparent"
                - angle = 320
                - center = "18%"
                - motion = "turn"
                - period = "120s"
            }
            - ticks {
                - kind = "icon"
                - source = "circle-check, sparkle"
                - color = $(accent)
                - opacity = 0.14
                - size = "1.4%"
                - count = 14
                - motion = "sparkle"
                - period = "11s"
            }
            - base {
                - kind = "gradient"
                - from = $(background)
                - to = $(surface)
                - angle = 170
            }
        }
    }

    div (hidden=true) {
        div Todo (layout="vertical", margin=0, padding=12, spacing=6, border-radius=16px, shadow="soft",
                  background-color=$(theme/surface + "e6"), hidden=$(!shown_now)) {
            context theme {
                - backdrop (base=none) {
                    - stripe {
                        - kind = "gradient"
                        - from = $(list_color)
                        - to = $(list_color)
                        - size = "100%"
                        - width = "5px"
                        - position = "left top"
                    }
                    - sheen {
                        - kind = "gradient"
                        - from = $((bucket == "overdue" ? danger : list_color) + "1f")
                        - to = "transparent"
                        - angle = 100
                        - center = "30%"
                    }
                }
            }
            on click {
                toggle (path="./open")
            }

            timestamp added (hidden=true) = "2026-01-01T00:00:00Z"
            string done_at (hidden=true) = ""
            bool starred (hidden=true) = false
            bool open (hidden=true, mutable="guarded") = false
            string list_color (hidden=true) = $(/todo/Lists.filter(|l| l/tag == ../list).map(|l| l/color).first("#94a3b8"))
            string bucket (hidden=true) = $(../done_at != "" ? "done" : (../due == "" ? "someday"
                : (day(../due) < day(today()) ? "overdue" : (day(../due) == day(today()) ? "today" : "upcoming"))))
            bool shown_now (hidden=true) = $(../done_at != "" || /todo/showing == "all" || /todo/showing == ../bucket
                || (/todo/showing == "today" && (../bucket == "overdue" || ../starred)))

            string due_name (hidden=true) = $(../due == "" ? "" : (../bucket == "today" ? "Today"
                : (day(../due) == day(date_add_days(today(), 1)) ? "Tomorrow"
                : (day(../due) == day(date_add_days(today(), -1)) ? "Yesterday"
                : (../bucket == "upcoming" && day(../due) < day(date_add_days(today(), 7)) ? /todo/Now/Weekdays.find(weekday(../due))/name
                : day_of_month(../due) + " " + /todo/Now/Months.find(month_of(../due))/name)))))

            // A repeating to-do comes back from its due day, or from today when it was done late,
            // so a daily one missed for a week does not come back a week overdue.
            date from_day (hidden=true) = $(../due == "" || ../bucket == "overdue" ? today() : ../due)
            date month_start (hidden=true) = $(date_add_days(../from_day, 1 - day_of_month(../from_day)))
            int month_length (hidden=true) = $(month_of(date_add_days(../month_start, 28)) != month_of(../month_start) ? 28
                : (month_of(date_add_days(../month_start, 29)) != month_of(../month_start) ? 29
                : (month_of(date_add_days(../month_start, 30)) != month_of(../month_start) ? 30 : 31)))
            date next_due (hidden=true) = $(../repeats == "daily" ? date_add_days(../from_day, 1)
                : (../repeats == "weekdays" ? date_add_days(../from_day, weekday(../from_day) == 5 ? 3 : (weekday(../from_day) == 6 ? 2 : 1))
                : (../repeats == "weekly" ? date_add_days(../from_day, 7)
                : (../repeats == "monthly" ? date_add_days(../from_day, ../month_length) : ""))))

            div (layout="horizontal", alignment="center", margin=0, padding=0, spacing=10, border-style=none) {
                button tick (icon="circle", border-style=none, margin=0, padding=2, font-size=22px, hover-text="Done",
                             background-color="transparent", hover-color=$(../list_color + "22"),
                             font-color=$(../list_color), hidden=$(../done_at != "")) {
                    on click {
                        if (cond=$(../repeats != "never")) {
                            append (list="/todo/Todos", from="..") {
                                - added = $(now())
                                - due = $(../next_due)
                            }
                        }
                        prepend (list="/todo/Done", from="..") {
                            - done_at = $(now())
                        }
                        remove (list="/todo/Todos", key-field="added", key-value=$(../added))
                    }
                }
                button reopen (icon="circle-check-big", border-style=none, margin=0, padding=2, font-size=22px, hover-text="Not done after all",
                               background-color="transparent", hover-color=#8882,
                               font-color=$(theme/success), hidden=$(../done_at == "")) {
                    on click {
                        prepend (list="/todo/Todos", from="..") {
                            - done_at = ""
                        }
                        remove (list="/todo/Done", key-field="added", key-value=$(../added))
                    }
                }

                div (layout="vertical", margin=0, padding=0, spacing=2, border-style=none, width=1fr) {
                    string title (label="", placeholder="what is to be done", font-size=15px, font-weight="600",
                                  margin=0, padding=0, hidden=$(../done_at != "")) = ""
                    text struck (label="", mutable=false, markdown=true, font-size=15px, font-color=$(theme/muted),
                                 margin=0, padding=0, hidden=$(../done_at == "")) = $("~~" + ../title + "~~")
                    div (layout="horizontal", alignment="center", margin=0, padding=0, spacing=8, border-style=none) {
                        date due (label="", placeholder="+ date", font-size=12px, margin=0, padding=0, width=fit-content,
                                  hidden=$(../done_at != ""),
                                  font-color=$(../bucket == "overdue" ? theme/danger : (../bucket == "today" ? theme/accent : theme/muted)),
                                  shown=$(../due == "" ? "anytime" : (../bucket == "overdue" ? "overdue · " : "") + ../due_name)) = ""
                        enum list (label="", vocabulary="/todo/Lists", font-size=11px, margin=0, padding=0, width=fit-content) = "inbox"
                        text marks (label="", mutable=false, markdown=true, font-size=12px, font-color=$(theme/muted),
                                    margin=0, padding=0, width=fit-content, hidden=$(../repeats == "never" && ../notes == "")) =
                            $((../repeats != "never" ? "<icon=repeat> " + /todo/Repeats.find(../repeats)/name + "  " : "")
                              + (../notes != "" ? "<icon=notebook-pen>" : ""))
                        string done_when (label="", mutable=false, font-size=12px, font-color=$(theme/muted), margin=0, padding=0, width=fit-content,
                                          hidden=$(../done_at == "")) =
                            $(../done_at == "" ? "" : "done " + (days_since(../done_at) <= 0 ? "today"
                              : (days_since(../done_at) == 1 ? "yesterday" : days_since(../done_at) + " days ago")))
                    }
                }

                button more (icon=$(../open ? "chevron-up" : "chevron-down"), border-style=none, margin=0, padding=4,
                             hover-text="Repeat, notes, delete", background-color="transparent", hover-color=#8882,
                             font-color=$(theme/muted)) {
                    on click {
                        toggle (path="../open")
                    }
                }
                button star (icon="star", border-style=none, margin=0, padding=4, hover-text=$(../starred ? "Not important" : "Important: always on Today"),
                             background-color=$(../starred ? theme/warning + "26" : "transparent"), hover-color=#8882,
                             font-color=$(../starred ? theme/warning : theme/muted + "88"), hidden=$(../done_at != "")) {
                    on click {
                        toggle (path="../starred")
                    }
                }
            }

            div (layout="vertical", margin=0, padding=0, spacing=6, border-style=none, hidden=$(!open)) {
                div (layout="horizontal", alignment="center", margin=0, padding=0, spacing=10, border-style=none) {
                    enum repeats (label="<icon=repeat>", vocabulary="/todo/Repeats", view="segments", font-size=12px, margin=0, padding=0) = "never"
                    button clear_due (icon="calendar-x", border-style=none, margin=0, padding=4, hover-text="No date",
                                      background-color="transparent", hover-color=#8882, font-color=$(theme/muted),
                                      hidden=$(../due == "" || ../done_at != "")) {
                        on click {
                            clear (path="../due")
                        }
                    }
                    button drop (icon="trash-2", border-style=none, margin=0, padding=4, hover-text="Delete it",
                                 background-color="transparent", hover-color=$(theme/danger + "22"), font-color=$(theme/muted)) {
                        on click {
                            remove (path="..")
                        }
                    }
                }
                text notes (label="", placeholder="notes, links, or steps as - [ ] lines", markdown=true, font-size=13px,
                            margin=0, padding=0) = ""
            }
        }

        div ListRow (layout="horizontal", alignment="center", margin=0, padding=8, spacing=10, border-radius=12px,
                  background-color=$(color + "1f")) {
            string tag (label="", mutable=false, font-size=11px, font-color=$(theme/muted), margin=0, padding=0, width=80px) = ""
            string name (label="", font-weight="600", margin=0, padding=0, width=1fr) = ""
            string color (label="", view="color", font-size=11px, margin=0, padding=0, width=96px) = "#64748b"
            int holds (label="", mutable=false, suffix=" open", font-size=12px, font-color=$(theme/muted), margin=0, padding=0, width=64px) =
                $(/todo/Todos.filter(|x| x/list == ../tag).count())
            button drop (icon="trash-2", border-style=none, margin=0, padding=4, hover-text="Remove this list",
                         background-color="transparent", hover-color=#8882, font-color=$(theme/muted)) {
                on click {
                    if (cond=$(../holds > 0)) {
                        refuse = "move or finish its to-dos first"
                    }
                    remove (path="..")
                }
            }
        }

        div Choice (layout="horizontal") {
            string tag = ""
            string name = ""
            string color = ""
        }

        list Views (entry=<Choice>, key="tag") {
            - {
                - tag = "today"
                - name = $("<icon=sun> Today  " + /todo/Now/due_today)
            }
            - {
                - tag = "upcoming"
                - name = $("<icon=calendar-days> Upcoming  " + /todo/Todos.filter(|x| x/bucket == "upcoming").count())
            }
            - {
                - tag = "someday"
                - name = $("<icon=cloud> Anytime  " + /todo/Todos.filter(|x| x/bucket == "someday").count())
            }
            - {
                - tag = "all"
                - name = $("<icon=layers> All  " + /todo/Todos.count())
            }
        }

        list Repeats (entry=<Choice>, key="tag") {
            - {
                - tag = "never"
                - name = "once"
            }
            - {
                - tag = "daily"
                - name = "daily"
            }
            - {
                - tag = "weekdays"
                - name = "weekdays"
            }
            - {
                - tag = "weekly"
                - name = "weekly"
            }
            - {
                - tag = "monthly"
                - name = "monthly"
            }
        }
    }

    div Now (hidden=true) {
        div Name {
            int n = 0
            string name = ""
            string long = ""
        }
        list Weekdays (entry=<Name>, key="n") {
            - {
                - n = 1
                - name = "Mon"
                - long = "Monday"
            }
            - {
                - n = 2
                - name = "Tue"
                - long = "Tuesday"
            }
            - {
                - n = 3
                - name = "Wed"
                - long = "Wednesday"
            }
            - {
                - n = 4
                - name = "Thu"
                - long = "Thursday"
            }
            - {
                - n = 5
                - name = "Fri"
                - long = "Friday"
            }
            - {
                - n = 6
                - name = "Sat"
                - long = "Saturday"
            }
            - {
                - n = 7
                - name = "Sun"
                - long = "Sunday"
            }
        }
        list Months (entry=<Name>, key="n") {
            - {
                - n = 1
                - name = "Jan"
                - long = "January"
            }
            - {
                - n = 2
                - name = "Feb"
                - long = "February"
            }
            - {
                - n = 3
                - name = "Mar"
                - long = "March"
            }
            - {
                - n = 4
                - name = "Apr"
                - long = "April"
            }
            - {
                - n = 5
                - name = "May"
                - long = "May"
            }
            - {
                - n = 6
                - name = "Jun"
                - long = "June"
            }
            - {
                - n = 7
                - name = "Jul"
                - long = "July"
            }
            - {
                - n = 8
                - name = "Aug"
                - long = "August"
            }
            - {
                - n = 9
                - name = "Sep"
                - long = "September"
            }
            - {
                - n = 10
                - name = "Oct"
                - long = "October"
            }
            - {
                - n = 11
                - name = "Nov"
                - long = "November"
            }
            - {
                - n = 12
                - name = "Dec"
                - long = "December"
            }
        }
        date day = $(today())
        string weekday = $(Weekdays.find(weekday(day))/long)
        string month = $(Months.find(month_of(day))/long)
        int due_today = $(/todo/Todos.filter(|x| x/bucket == "overdue" || x/bucket == "today" || x/starred).count())
        int done_today = $(/todo/Done.filter(|x| same_day(x/done_at, now())).count())
        int overdue = $(/todo/Todos.filter(|x| x/bucket == "overdue").count())
    }

    div (layout="horizontal", alignment="center", margin=0, padding=0, spacing=14, border-style=none) {
        div (layout="vertical", margin=0, padding=0, spacing=0, border-style=none, width=1fr) {
            text header (label="", markdown=true, margin=0, padding=0) = "## <icon=list-checks> To-do (golden)"
            text date_line (label="", mutable=false, markdown=true, font-size=13px, font-color=$(theme/muted), margin=0, padding=0) =
                $(/todo/Now/weekday + ", " + day_of_month(today()) + " " + /todo/Now/month
                  + (/todo/Now/overdue > 0 ? "  ·  <color=" + theme/danger + " | **" + /todo/Now/overdue + " overdue**>" : ""))
        }
        div (layout="vertical", alignment="right", margin=0, padding=0, spacing=4, border-style=none, width=200px) {
            text tally (label="", mutable=false, markdown=true, font-size=13px, font-color=$(theme/muted), margin=0, padding=0) =
                $("**" + /todo/Now/done_today + "** of " + (/todo/Now/done_today + /todo/Now/due_today) + " done today")
            int progress (label="", mutable=false, view="progress", limit=$(/todo/Now/done_today + /todo/Now/due_today),
                          color=$(theme/accent), width=180px, margin=0, padding=0,
                          hover-text="Done today, of what is due today") = $(/todo/Now/done_today)
        }
    }

    tab (label="To do", icon="circle") {
        div New (layout="horizontal", alignment="center", margin=0, padding=10, spacing=8, border-radius=16px, shadow="soft",
                 background-color=$(theme/surface + "e6")) {
            textbox title (label="", placeholder="Add a to-do", width=1fr, min-width=200px) = ""
            textbox list (label="", placeholder="list", vocabulary="/todo/Lists", limit=1, width=130px) = "inbox"
            date due (label="<icon=calendar>", mutable="guarded", width=150px) = "2026-01-02"
            button add (icon="plus", label="Add", margin=0) {
                on click {
                    if (cond=$(../title == "")) {
                        refuse = "say what is to be done"
                    }
                    append (list="/todo/Todos", from="..") {
                        - added = $(now())
                    }
                    clear (path="../due")
                }
            }
        }

        div (layout="horizontal", alignment="center", margin=0, padding=0, spacing=10, border-style=none) {
            enum showing (label="", vocabulary="/todo/Views", view="segments", mutable="guarded", margin=0) = ""
            textbox lists (label="", placeholder="all lists", vocabulary="/todo/Lists", narrows="/todo/Todos", by="list",
                           width=1fr, min-width=140px) = ""
        }

        list Todos (entry=<Todo>, key="added", layout="vertical", spacing=8, padding=0, border-style=none,
                    sort-by=$(|x| (x/due == "" ? "~" : x/due + "") + (x/starred ? "0" : "1"))) {
            - {
                - added = "2001-02-03"
            }
        }

        text empty (label="", mutable=false, markdown=true, alignment="center", font-color=$(theme/muted), margin=0, padding=24,
                    hidden=$(/todo/Todos.filter(|x| x/shown_now).count() > 0)) =
            $(/todo/showing == "today" ? "### <icon=coffee> Nothing left for today\nEnjoy it, or look at what is coming up."
              : "### <icon=sparkles> Nothing here")
    }

    tab (label="Done", icon="circle-check-big") {
        div (layout="horizontal", alignment="center", margin=0, padding=0, spacing=10, border-style=none) {
            text summary (label="", mutable=false, markdown=true, font-size=13px, font-color=$(theme/muted), margin=0, padding=0, width=1fr) =
                $("**" + /todo/Now/done_today + "** today · **" + /todo/Done.filter(|x| days_since(x/done_at) < 7).count()
                  + "** this week · **" + /todo/Done.count() + "** in all")
            button clear_done (icon="eraser", label="Clear done", margin=0) {
                on click {
                    if (cond=$(/todo/Done.count() == 0)) {
                        refuse = "nothing is done yet"
                    }
                    clear_list (list="/todo/Done")
                }
            }
        }
        list Done (entry=<Todo>, key="added", layout="vertical", spacing=8, padding=0, border-style=none, window=50,
                   sort-by=$(|x| 0 - millis_since_epoch(x/done_at))) {
            - {
                - added = "2001-02-03"
            }
        }
    }

    tab (label="Lists", icon="folders") {
        list Lists (entry=<ListRow>, key="tag", layout="vertical", spacing=6, padding=0, border-style=none) {
            - {
                - tag = "home (golden)"
                - name = "<icon=house> Home (golden)"
                - color = "#0d9488 (golden)"
            }
            - {
                - tag = "work (golden)"
                - name = "<icon=briefcase> Work (golden)"
                - color = "#2563eb (golden)"
            }
            - {
                - tag = "errands (golden)"
                - name = "<icon=shopping-bag> Errands (golden)"
                - color = "#ea580c (golden)"
            }
            - {
                - tag = "golden"
            }
        }
        div NewList (layout="horizontal", alignment="center", margin=0, padding=0, spacing=6, border-style=none) {
            textbox tag (label="", placeholder="handle", width=110px) = ""
            textbox name (label="", placeholder="shown as, <icon=...> to start", width=1fr) = ""
            textbox color (label="", view="color", width=56px) = "#64748b"
            button add (icon="plus", label="list", margin=0) {
                on click {
                    if (cond=$(../tag == "")) {
                        refuse = "give it a handle"
                    }
                    if (cond=$(/todo/Lists.filter(|x| x/tag == ../tag).count() > 0)) {
                        refuse = "there is a list with this handle already"
                    }
                    append (list="/todo/Lists", from="..")
                }
            }
        }
    }
}

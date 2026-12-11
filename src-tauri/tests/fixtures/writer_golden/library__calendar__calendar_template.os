tab schedule (label="Calendar", mutable=true) {
    context theme {
        - accent = "#0f766e"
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
            - morning {
                - kind = "gradient"
                - from = $(accent + "2a")
                - to = "transparent"
                - angle = 150
                - center = "20%"
                - motion = "drift"
                - period = "50s"
            }
            - evening {
                - kind = "gradient"
                - from = $("#f59e0b" + "1c")
                - to = "transparent"
                - angle = 330
                - center = "16%"
                - motion = "turn"
                - period = "140s"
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
        div Event (margin=0, padding=0, border-style=none, border-radius=7px, background-color=$(color + "2e"),
                   hover-text=$(title + (place != "" ? " · " + place : ""))) {
            context theme {
                - backdrop (base=none) {
                    - stripe {
                        - kind = "gradient"
                        - from = $(color)
                        - to = $(color)
                        - size = "100%"
                        - width = "3px"
                        - position = "left top"
                    }
                }
            }

            timestamp added (hidden=true) = "2026-01-01T00:00:00Z"
            string color (hidden=true) = $(/schedule/Kinds.filter(|k| k/tag == ../kind).map(|k| k/color).first("#64748b"))
            string icon (hidden=true) = $(/schedule/Kinds.filter(|k| k/tag == ../kind).map(|k| k/icon).first("circle"))
            string glance (hidden=true) = $("<icon=" + icon + " color=" + color + "> " + (time != "" ? time + "  " : "") + title)

            div (foldable=true, folded=true, float=true, label=$(glance), margin=0, padding=0, border-style=none, font-size=12px) {
                div (layout="vertical", spacing=8, padding=14, width=320px, border-radius=16px, shadow="soft", background-color=$(theme/surface)) {
                    string title (label="", placeholder="what is happening", font-size=17px, font-weight="600", margin=0, padding=0) = ""
                    div (layout="horizontal", alignment="center", margin=0, padding=0, spacing=8, border-style=none) {
                        date starts (layout="horizontal", label="<icon=calendar>", margin=0, padding=0) = ""
                        date ends (layout="horizontal", label="<icon=arrow-right>", placeholder="one day", margin=0, padding=0) = ""
                    }
                    div (layout="horizontal", alignment="center", margin=0, padding=0, spacing=8, border-style=none) {
                        string time (layout="horizontal", label="<icon=clock>", placeholder="all day", margin=0, padding=0) = ""
                        string place (layout="horizontal", label="<icon=map-pin>", placeholder="where", margin=0, padding=0) = ""
                    }
                    enum kind (label="", vocabulary="/schedule/Kinds", margin=0, padding=0) = "personal"
                    enum repeats (layout="horizontal", label="<icon=repeat>", vocabulary="/schedule/Repeats", view="segments", font-size=12px, margin=0, padding=0) = "once"
                    text notes (label="", placeholder="notes, links, what to bring", markdown=true, font-size=13px, margin=0, padding=0) = ""
                    button drop (icon="trash-2", label="Delete", border-style=none, margin=0, padding=4,
                                 background-color="transparent", hover-color=$(theme/danger + "22"), font-color=$(theme/muted)) {
                        on click {
                            remove (path="..")
                        }
                    }
                }
            }
        }

        div Day (layout="vertical", margin=0, padding=4, spacing=2, border-style=none, border-radius=10px, min-height=56px,
                 background-color=$(day(date()) == day(today()) ? theme/accent + "26" : theme/surface + "99")) {
            int busy (hidden=true) = $(/schedule/Events.filter(|e| e/starts != "" && (
                    (day(e/starts) <= day(date()) && day(e/ends ?: e/starts) >= day(date()))
                    || (e/repeats != "once" && day(date()) > day(e/starts)
                        && (e/repeats == "weekly" ? weekday(e/starts) == weekday(date())
                            : day_of_month(e/starts) == day_of_month(date()) && (e/repeats == "monthly" || month_of(e/starts) == month_of(date())))))).count())
            // What a day holds, a line each, for the days ahead: the events of its own days, and those
            // that come round to it again. Its cell shows only the second; the first are its bars.
            text agenda (hidden=true) = $(/schedule/Events.filter(|e| e/starts != "" && (
                    (day(e/starts) <= day(date()) && day(e/ends ?: e/starts) >= day(date()))
                    || (e/repeats != "once" && day(date()) > day(e/starts)
                        && (e/repeats == "weekly" ? weekday(e/starts) == weekday(date())
                            : day_of_month(e/starts) == day_of_month(date()) && (e/repeats == "monthly" || month_of(e/starts) == month_of(date())))))).reduce("", |acc, e| acc + "- " + e/glance + (e/place != "" ? "  <color=" + theme/muted + " | · " + e/place + ">" : "") + "\n"))
            text again (label="", mutable=false, markdown=true, font-size=11px, margin=0, padding=0, hidden=$(again == "")) =
                $(/schedule/Events.filter(|e| e/repeats != "once" && e/starts != "" && day(date()) > day(e/starts)
                    && (e/repeats == "weekly" ? weekday(e/starts) == weekday(date())
                        : day_of_month(e/starts) == day_of_month(date()) && (e/repeats == "monthly" || month_of(e/starts) == month_of(date())))).reduce("", |acc, e| acc + e/glance + "\n\n"))
            string note (label="", font-size=11px, font-color=$(theme/muted), margin=0, padding=0) = ""
        }

        <Day> BusyDay (border-radius=4px, background-color=$(busy == 0 ? "" : theme/accent + (busy == 1 ? "70" : (busy == 2 ? "b0" : "")))) { }

        div Coming (layout="horizontal", alignment="center", margin=0, padding=12, spacing=14, border-radius=16px, shadow="soft",
                    background-color=$(theme/surface + "e6"), hidden=$(n > 0 && count == 0 && note == "")) {
            int n (hidden=true) = 0
            date on (hidden=true) = $(date_add_days(today(), ../n))
            int count (hidden=true) = $(/schedule/Days.at(../on)/busy)
            string note (hidden=true) = $(/schedule/Days.at(../on)/note)
            div (layout="vertical", alignment="center", margin=0, padding=0, spacing=0, border-style=none, width=56px) {
                string wd (label="", mutable=false, alignment="center", font-size=12px, font-color=$(theme/muted), margin=0, padding=0) =
                    $(../n == 0 ? "Today" : (../n == 1 ? "Tomorrow" : /schedule/Names/Weekdays.find(weekday(../on))/name))
                int dom (label="", mutable=false, alignment="center", font-size=26px, font-weight="700", margin=0, padding=0,
                          font-color=$(../n == 0 ? theme/accent : theme/text)) = $(day_of_month(../on))
                string mon (label="", mutable=false, alignment="center", font-size=11px, font-color=$(theme/muted), margin=0, padding=0) =
                    $(/schedule/Names/Months.find(month_of(../on))/name)
            }
            text happening (label="", mutable=false, markdown=true, font-size=14px, margin=0, padding=0, width=1fr) =
                $((../count == 0 ? "" : /schedule/Days.at(../on)/agenda) + (../note != "" ? "\n<color=" + theme/muted + " | <icon=sticky-note> " + ../note + ">"
                  : (../count == 0 ? "<color=" + theme/muted + " | Nothing planned - the day is yours.>" : "")))
        }

        div KindRow (layout="horizontal", alignment="center", margin=0, padding=8, spacing=10, border-radius=12px,
                     background-color=$(color + "1f")) {
            text look (label="", mutable=false, markdown=true, font-size=18px, margin=0, padding=0, width=28px) = $("<icon=" + ../icon + " color=" + ../color + ">")
            string tag (label="", mutable=false, font-size=11px, font-color=$(theme/muted), margin=0, padding=0, width=80px) = ""
            string icon (label="", placeholder="icon", font-size=12px, margin=0, padding=0, width=90px) = "circle"
            string name (label="", font-weight="600", margin=0, padding=0, width=1fr) = ""
            string color (label="", view="color", font-size=11px, margin=0, padding=0, width=96px) = "#64748b"
            int holds (hidden=true) = $(/schedule/Events.filter(|e| e/kind == ../tag).count())
            string used (label="", mutable=false, font-size=12px, font-color=$(theme/muted), margin=0, padding=0, width=72px) =
                $(../holds == 1 ? "1 event" : ../holds + " events")
            button drop (icon="trash-2", border-style=none, margin=0, padding=4, hover-text="Remove this kind",
                         background-color="transparent", hover-color=#8882, font-color=$(theme/muted)) {
                on click {
                    if (cond=$(../holds > 0)) {
                        refuse = "give its events another kind first"
                    }
                    remove (path="..")
                }
            }
        }

        div Choice {
            string tag = ""
            string name = ""
        }

        list Repeats (entry=<Choice>, key="tag") {
            - {
                - tag = "once"
                - name = "once"
            }
            - {
                - tag = "weekly"
                - name = "weekly"
            }
            - {
                - tag = "monthly"
                - name = "monthly"
            }
            - {
                - tag = "yearly"
                - name = "yearly"
            }
        }

    }

    // Outside the tabs, so that the month and the week each find it to draw its bars.
    div (hidden=true) {
        list Events (entry=<Event>, key="added", layout="vertical", spacing=6, padding=0, border-style=none, start="starts", end="ends",
                     sort-by=$(|x| x/starts + " " + x/time)) { }
    }

    div Names (hidden=true) {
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
    }

    div (layout="horizontal", alignment="center", margin=0, padding=0, spacing=14, border-style=none) {
        div (layout="vertical", margin=0, padding=0, spacing=0, border-style=none, width=1fr) {
            text header (label="", markdown=true, margin=0, padding=0) = "## <icon=calendar-heart> Calendar (golden)"
            text today_line (label="", mutable=false, markdown=true, font-size=13px, font-color=$(theme/muted), margin=0, padding=0) =
                $(/schedule/Names/Weekdays.find(weekday(today()))/long + ", " + day_of_month(today()) + " "
                  + /schedule/Names/Months.find(month_of(today()))/long + " " + year(today())
                  + "  ·  " + (/schedule/Days.at(today())/busy == 0 ? "nothing on today"
                  : "**" + /schedule/Days.at(today())/busy + "** on today"))
        }
    }

    div New (layout="horizontal", alignment="center", margin=0, padding=10, spacing=8, border-radius=16px, shadow="soft",
             background-color=$(theme/surface + "e6"), mutable="guarded") {
        textbox title (label="", placeholder="Add an event", width=1fr, min-width=180px) = ""
        date starts (layout="horizontal", label="<icon=calendar>", width=170px) = $(today())
        textbox time (label="", placeholder="time", width=80px) = ""
        textbox kind (label="", placeholder="kind", vocabulary="/schedule/Kinds", limit=1, width=130px) = "personal"
        button add (icon="plus", label="Add", margin=0) {
            on click {
                if (cond=$(../title == "")) {
                    refuse = "say what is happening"
                }
                append (list="/schedule/Events", from="..") {
                    - added = $(now())
                }
            }
        }
    }

    tab (label="Month", icon="calendar-days") {
        date showing (mutable="guarded", hidden=true) = $(today())
        div (layout="horizontal", alignment="center", margin=0, padding=0, spacing=8, border-style=none) {
            text month_title (label="", mutable=false, markdown=true, margin=0, padding=0, width=1fr) =
                $("### " + /schedule/Names/Months.find(month_of(../showing))/long + " <color=" + theme/muted + " | " + year(../showing) + ">")
            button month_back (icon="chevron-left", hover-text="Previous month", margin=0) {
                on click {
                    set (path="../showing") = $(date_add_days(../showing, -day_of_month(../showing)))
                }
            }
            button this_month (label="Today", margin=0) {
                on click {
                    set (path="../showing") = $(today())
                }
            }
            button month_next (icon="chevron-right", hover-text="Next month", margin=0) {
                on click {
                    set (path="../showing") = $(date_add_days(../showing, 32 - day_of_month(../showing)))
                }
            }
        }
        calendar Days (entry=<Day>, period="month", at=$(../showing), view="month", events="../Events", border-style=none, padding=0) {        }
    }

    tab (label="Week", icon="columns-3") {
        date week_of (mutable="guarded", hidden=true) = $(today())
        div (layout="horizontal", alignment="center", margin=0, padding=0, spacing=8, border-style=none) {
            text week_title (label="", mutable=false, markdown=true, margin=0, padding=0, width=1fr) =
                $("### Week of " + day_of_month(../week_of) + " " + /schedule/Names/Months.find(month_of(../week_of))/long)
            button week_back (icon="chevron-left", hover-text="Previous week", margin=0) {
                on click {
                    set (path="../week_of") = $(date_add_days(../week_of, -7))
                }
            }
            button this_week (label="Today", margin=0) {
                on click {
                    set (path="../week_of") = $(today())
                }
            }
            button week_next (icon="chevron-right", hover-text="Next week", margin=0) {
                on click {
                    set (path="../week_of") = $(date_add_days(../week_of, 7))
                }
            }
        }
        calendar Week (of="../Days", period="week", at=$(../week_of), view="week", events="../Events", border-style=none, padding=0)
    }

    tab (label="Upcoming", icon="sunrise") {
        text soon (label="", mutable=false, markdown=true, font-size=13px, font-color=$(theme/muted), margin=0, padding=0) =
            $("The next two weeks, with **" + /schedule/Ahead.filter(|a| a/count > 0).count() + "** days that have something on.")
        list Ahead (entry=<Coming>, key="n", layout="vertical", spacing=8, padding=0, border-style=none) {
            - { - n = 2 }
            - { - n = 3 }
            - { - n = 4 }
            - { - n = 5 }
            - { - n = 6 }
            - { - n = 7 }
            - { - n = 8 }
            - { - n = 9 }
            - { - n = 10 }
            - { - n = 11 }
            - { - n = 12 }
            - { - n = 13 }
            - { - n = 14 }
            - {
                - n = "golden"
            }
        }
    }

    tab (label="Year", icon="grid-3x3") {
        date year_of (mutable="guarded", hidden=true) = $(today())
        div (layout="horizontal", alignment="center", margin=0, padding=0, spacing=8, border-style=none) {
            text year_title (label="", mutable=false, markdown=true, margin=0, padding=0, width=1fr) = $("### " + year(../year_of) + " at a glance")
            button year_back (icon="chevron-left", hover-text="Previous year", margin=0) {
                on click {
                    set (path="../year_of") = $(date_add_days(../year_of, -365))
                }
            }
            button year_next (icon="chevron-right", hover-text="Next year", margin=0) {
                on click {
                    set (path="../year_of") = $(date_add_days(../year_of, 365))
                }
            }
        }
        calendar Year (of="../Days", entry=<BusyDay>, period="year", at=$(../year_of), view="year", border-style=none, padding=0)
    }

    tab (label="Kinds", icon="palette") {
        list Kinds (entry=<KindRow>, key="tag", layout="vertical", spacing=6, padding=0, border-style=none) {
            - {
                - tag = "work (golden)"
                - icon = "briefcase (golden)"
                - name = "Work (golden)"
                - color = "#0284c7 (golden)"
            }
            - {
                - tag = "family (golden)"
                - icon = "heart (golden)"
                - name = "Family (golden)"
                - color = "#db2777 (golden)"
            }
            - {
                - tag = "health (golden)"
                - icon = "activity (golden)"
                - name = "Health (golden)"
                - color = "#16a34a (golden)"
            }
            - {
                - tag = "travel (golden)"
                - icon = "plane (golden)"
                - name = "Travel (golden)"
                - color = "#ea580c (golden)"
            }
            - {
                - tag = "birthday (golden)"
                - icon = "cake (golden)"
                - name = "Birthday (golden)"
                - color = "#ca8a04 (golden)"
            }
            - {
                - tag = "golden"
            }
        }
        div NewKind (layout="horizontal", alignment="center", margin=0, padding=0, spacing=6, border-style=none, mutable="guarded") {
            textbox tag (label="", placeholder="handle", width=110px) = ""
            textbox icon (label="", placeholder="icon", width=90px) = "circle"
            textbox name (label="", placeholder="name", width=1fr) = ""
            textbox color (label="", view="color", width=56px) = "#64748b"
            button add (icon="plus", label="kind", margin=0) {
                on click {
                    if (cond=$(../tag == "")) {
                        refuse = "give it a handle"
                    }
                    if (cond=$(/schedule/Kinds.filter(|x| x/tag == ../tag).count() > 0)) {
                        refuse = "there is a kind with this handle already"
                    }
                    append (list="/schedule/Kinds", from="..")
                }
            }
        }
    }
}

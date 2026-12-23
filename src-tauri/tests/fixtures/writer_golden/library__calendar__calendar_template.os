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
        calendar Days (entry=<Day>, period="month", at=$(../showing), view="month", events="../Events", border-style=none, padding=0) {
            - 2026-01-01 {
                - note = " (golden)"
            }
            - 2026-01-02 {
                - note = " (golden)"
            }
            - 2026-01-03 {
                - note = " (golden)"
            }
            - 2026-01-04 {
                - note = " (golden)"
            }
            - 2026-01-05 {
                - note = " (golden)"
            }
            - 2026-01-06 {
                - note = " (golden)"
            }
            - 2026-01-07 {
                - note = " (golden)"
            }
            - 2026-01-08 {
                - note = " (golden)"
            }
            - 2026-01-09 {
                - note = " (golden)"
            }
            - 2026-01-10 {
                - note = " (golden)"
            }
            - 2026-01-11 {
                - note = " (golden)"
            }
            - 2026-01-12 {
                - note = " (golden)"
            }
            - 2026-01-13 {
                - note = " (golden)"
            }
            - 2026-01-14 {
                - note = " (golden)"
            }
            - 2026-01-15 {
                - note = " (golden)"
            }
            - 2026-01-16 {
                - note = " (golden)"
            }
            - 2026-01-17 {
                - note = " (golden)"
            }
            - 2026-01-18 {
                - note = " (golden)"
            }
            - 2026-01-19 {
                - note = " (golden)"
            }
            - 2026-01-20 {
                - note = " (golden)"
            }
            - 2026-01-21 {
                - note = " (golden)"
            }
            - 2026-01-22 {
                - note = " (golden)"
            }
            - 2026-01-23 {
                - note = " (golden)"
            }
            - 2026-01-24 {
                - note = " (golden)"
            }
            - 2026-01-25 {
                - note = " (golden)"
            }
            - 2026-01-26 {
                - note = " (golden)"
            }
            - 2026-01-27 {
                - note = " (golden)"
            }
            - 2026-01-28 {
                - note = " (golden)"
            }
            - 2026-01-29 {
                - note = " (golden)"
            }
            - 2026-01-30 {
                - note = " (golden)"
            }
            - 2026-01-31 {
                - note = " (golden)"
            }
            - 2026-02-01 {
                - note = " (golden)"
            }
            - 2026-02-02 {
                - note = " (golden)"
            }
            - 2026-02-03 {
                - note = " (golden)"
            }
            - 2026-02-04 {
                - note = " (golden)"
            }
            - 2026-02-05 {
                - note = " (golden)"
            }
            - 2026-02-06 {
                - note = " (golden)"
            }
            - 2026-02-07 {
                - note = " (golden)"
            }
            - 2026-02-08 {
                - note = " (golden)"
            }
            - 2026-02-09 {
                - note = " (golden)"
            }
            - 2026-02-10 {
                - note = " (golden)"
            }
            - 2026-02-11 {
                - note = " (golden)"
            }
            - 2026-02-12 {
                - note = " (golden)"
            }
            - 2026-02-13 {
                - note = " (golden)"
            }
            - 2026-02-14 {
                - note = " (golden)"
            }
            - 2026-02-15 {
                - note = " (golden)"
            }
            - 2026-02-16 {
                - note = " (golden)"
            }
            - 2026-02-17 {
                - note = " (golden)"
            }
            - 2026-02-18 {
                - note = " (golden)"
            }
            - 2026-02-19 {
                - note = " (golden)"
            }
            - 2026-02-20 {
                - note = " (golden)"
            }
            - 2026-02-21 {
                - note = " (golden)"
            }
            - 2026-02-22 {
                - note = " (golden)"
            }
            - 2026-02-23 {
                - note = " (golden)"
            }
            - 2026-02-24 {
                - note = " (golden)"
            }
            - 2026-02-25 {
                - note = " (golden)"
            }
            - 2026-02-26 {
                - note = " (golden)"
            }
            - 2026-02-27 {
                - note = " (golden)"
            }
            - 2026-02-28 {
                - note = " (golden)"
            }
            - 2026-03-01 {
                - note = " (golden)"
            }
            - 2026-03-02 {
                - note = " (golden)"
            }
            - 2026-03-03 {
                - note = " (golden)"
            }
            - 2026-03-04 {
                - note = " (golden)"
            }
            - 2026-03-05 {
                - note = " (golden)"
            }
            - 2026-03-06 {
                - note = " (golden)"
            }
            - 2026-03-07 {
                - note = " (golden)"
            }
            - 2026-03-08 {
                - note = " (golden)"
            }
            - 2026-03-09 {
                - note = " (golden)"
            }
            - 2026-03-10 {
                - note = " (golden)"
            }
            - 2026-03-11 {
                - note = " (golden)"
            }
            - 2026-03-12 {
                - note = " (golden)"
            }
            - 2026-03-13 {
                - note = " (golden)"
            }
            - 2026-03-14 {
                - note = " (golden)"
            }
            - 2026-03-15 {
                - note = " (golden)"
            }
            - 2026-03-16 {
                - note = " (golden)"
            }
            - 2026-03-17 {
                - note = " (golden)"
            }
            - 2026-03-18 {
                - note = " (golden)"
            }
            - 2026-03-19 {
                - note = " (golden)"
            }
            - 2026-03-20 {
                - note = " (golden)"
            }
            - 2026-03-21 {
                - note = " (golden)"
            }
            - 2026-03-22 {
                - note = " (golden)"
            }
            - 2026-03-23 {
                - note = " (golden)"
            }
            - 2026-03-24 {
                - note = " (golden)"
            }
            - 2026-03-25 {
                - note = " (golden)"
            }
            - 2026-03-26 {
                - note = " (golden)"
            }
            - 2026-03-27 {
                - note = " (golden)"
            }
            - 2026-03-28 {
                - note = " (golden)"
            }
            - 2026-03-29 {
                - note = " (golden)"
            }
            - 2026-03-30 {
                - note = " (golden)"
            }
            - 2026-03-31 {
                - note = " (golden)"
            }
            - 2026-04-01 {
                - note = " (golden)"
            }
            - 2026-04-02 {
                - note = " (golden)"
            }
            - 2026-04-03 {
                - note = " (golden)"
            }
            - 2026-04-04 {
                - note = " (golden)"
            }
            - 2026-04-05 {
                - note = " (golden)"
            }
            - 2026-04-06 {
                - note = " (golden)"
            }
            - 2026-04-07 {
                - note = " (golden)"
            }
            - 2026-04-08 {
                - note = " (golden)"
            }
            - 2026-04-09 {
                - note = " (golden)"
            }
            - 2026-04-10 {
                - note = " (golden)"
            }
            - 2026-04-11 {
                - note = " (golden)"
            }
            - 2026-04-12 {
                - note = " (golden)"
            }
            - 2026-04-13 {
                - note = " (golden)"
            }
            - 2026-04-14 {
                - note = " (golden)"
            }
            - 2026-04-15 {
                - note = " (golden)"
            }
            - 2026-04-16 {
                - note = " (golden)"
            }
            - 2026-04-17 {
                - note = " (golden)"
            }
            - 2026-04-18 {
                - note = " (golden)"
            }
            - 2026-04-19 {
                - note = " (golden)"
            }
            - 2026-04-20 {
                - note = " (golden)"
            }
            - 2026-04-21 {
                - note = " (golden)"
            }
            - 2026-04-22 {
                - note = " (golden)"
            }
            - 2026-04-23 {
                - note = " (golden)"
            }
            - 2026-04-24 {
                - note = " (golden)"
            }
            - 2026-04-25 {
                - note = " (golden)"
            }
            - 2026-04-26 {
                - note = " (golden)"
            }
            - 2026-04-27 {
                - note = " (golden)"
            }
            - 2026-04-28 {
                - note = " (golden)"
            }
            - 2026-04-29 {
                - note = " (golden)"
            }
            - 2026-04-30 {
                - note = " (golden)"
            }
            - 2026-05-01 {
                - note = " (golden)"
            }
            - 2026-05-02 {
                - note = " (golden)"
            }
            - 2026-05-03 {
                - note = " (golden)"
            }
            - 2026-05-04 {
                - note = " (golden)"
            }
            - 2026-05-05 {
                - note = " (golden)"
            }
            - 2026-05-06 {
                - note = " (golden)"
            }
            - 2026-05-07 {
                - note = " (golden)"
            }
            - 2026-05-08 {
                - note = " (golden)"
            }
            - 2026-05-09 {
                - note = " (golden)"
            }
            - 2026-05-10 {
                - note = " (golden)"
            }
            - 2026-05-11 {
                - note = " (golden)"
            }
            - 2026-05-12 {
                - note = " (golden)"
            }
            - 2026-05-13 {
                - note = " (golden)"
            }
            - 2026-05-14 {
                - note = " (golden)"
            }
            - 2026-05-15 {
                - note = " (golden)"
            }
            - 2026-05-16 {
                - note = " (golden)"
            }
            - 2026-05-17 {
                - note = " (golden)"
            }
            - 2026-05-18 {
                - note = " (golden)"
            }
            - 2026-05-19 {
                - note = " (golden)"
            }
            - 2026-05-20 {
                - note = " (golden)"
            }
            - 2026-05-21 {
                - note = " (golden)"
            }
            - 2026-05-22 {
                - note = " (golden)"
            }
            - 2026-05-23 {
                - note = " (golden)"
            }
            - 2026-05-24 {
                - note = " (golden)"
            }
            - 2026-05-25 {
                - note = " (golden)"
            }
            - 2026-05-26 {
                - note = " (golden)"
            }
            - 2026-05-27 {
                - note = " (golden)"
            }
            - 2026-05-28 {
                - note = " (golden)"
            }
            - 2026-05-29 {
                - note = " (golden)"
            }
            - 2026-05-30 {
                - note = " (golden)"
            }
            - 2026-05-31 {
                - note = " (golden)"
            }
            - 2026-06-01 {
                - note = " (golden)"
            }
            - 2026-06-02 {
                - note = " (golden)"
            }
            - 2026-06-03 {
                - note = " (golden)"
            }
            - 2026-06-04 {
                - note = " (golden)"
            }
            - 2026-06-05 {
                - note = " (golden)"
            }
            - 2026-06-06 {
                - note = " (golden)"
            }
            - 2026-06-07 {
                - note = " (golden)"
            }
            - 2026-06-08 {
                - note = " (golden)"
            }
            - 2026-06-09 {
                - note = " (golden)"
            }
            - 2026-06-10 {
                - note = " (golden)"
            }
            - 2026-06-11 {
                - note = " (golden)"
            }
            - 2026-06-12 {
                - note = " (golden)"
            }
            - 2026-06-13 {
                - note = " (golden)"
            }
            - 2026-06-14 {
                - note = " (golden)"
            }
            - 2026-06-15 {
                - note = " (golden)"
            }
            - 2026-06-16 {
                - note = " (golden)"
            }
            - 2026-06-17 {
                - note = " (golden)"
            }
            - 2026-06-18 {
                - note = " (golden)"
            }
            - 2026-06-19 {
                - note = " (golden)"
            }
            - 2026-06-20 {
                - note = " (golden)"
            }
            - 2026-06-21 {
                - note = " (golden)"
            }
            - 2026-06-22 {
                - note = " (golden)"
            }
            - 2026-06-23 {
                - note = " (golden)"
            }
            - 2026-06-24 {
                - note = " (golden)"
            }
            - 2026-06-25 {
                - note = " (golden)"
            }
            - 2026-06-26 {
                - note = " (golden)"
            }
            - 2026-06-27 {
                - note = " (golden)"
            }
            - 2026-06-28 {
                - note = " (golden)"
            }
            - 2026-06-29 {
                - note = " (golden)"
            }
            - 2026-06-30 {
                - note = " (golden)"
            }
            - 2026-07-01 {
                - note = " (golden)"
            }
            - 2026-07-02 {
                - note = " (golden)"
            }
            - 2026-07-03 {
                - note = " (golden)"
            }
            - 2026-07-04 {
                - note = " (golden)"
            }
            - 2026-07-05 {
                - note = " (golden)"
            }
            - 2026-07-06 {
                - note = " (golden)"
            }
            - 2026-07-07 {
                - note = " (golden)"
            }
            - 2026-07-08 {
                - note = " (golden)"
            }
            - 2026-07-09 {
                - note = " (golden)"
            }
            - 2026-07-10 {
                - note = " (golden)"
            }
            - 2026-07-11 {
                - note = " (golden)"
            }
            - 2026-07-12 {
                - note = " (golden)"
            }
            - 2026-07-13 {
                - note = " (golden)"
            }
            - 2026-07-14 {
                - note = " (golden)"
            }
            - 2026-07-15 {
                - note = " (golden)"
            }
            - 2026-07-16 {
                - note = " (golden)"
            }
            - 2026-07-17 {
                - note = " (golden)"
            }
            - 2026-07-18 {
                - note = " (golden)"
            }
            - 2026-07-19 {
                - note = " (golden)"
            }
            - 2026-07-20 {
                - note = " (golden)"
            }
            - 2026-07-21 {
                - note = " (golden)"
            }
            - 2026-07-22 {
                - note = " (golden)"
            }
            - 2026-07-23 {
                - note = " (golden)"
            }
            - 2026-07-24 {
                - note = " (golden)"
            }
            - 2026-07-25 {
                - note = " (golden)"
            }
            - 2026-07-26 {
                - note = " (golden)"
            }
            - 2026-07-27 {
                - note = " (golden)"
            }
            - 2026-07-28 {
                - note = " (golden)"
            }
            - 2026-07-29 {
                - note = " (golden)"
            }
            - 2026-07-30 {
                - note = " (golden)"
            }
            - 2026-07-31 {
                - note = " (golden)"
            }
            - 2026-08-01 {
                - note = " (golden)"
            }
            - 2026-08-02 {
                - note = " (golden)"
            }
            - 2026-08-03 {
                - note = " (golden)"
            }
            - 2026-08-04 {
                - note = " (golden)"
            }
            - 2026-08-05 {
                - note = " (golden)"
            }
            - 2026-08-06 {
                - note = " (golden)"
            }
            - 2026-08-07 {
                - note = " (golden)"
            }
            - 2026-08-08 {
                - note = " (golden)"
            }
            - 2026-08-09 {
                - note = " (golden)"
            }
            - 2026-08-10 {
                - note = " (golden)"
            }
            - 2026-08-11 {
                - note = " (golden)"
            }
            - 2026-08-12 {
                - note = " (golden)"
            }
            - 2026-08-13 {
                - note = " (golden)"
            }
            - 2026-08-14 {
                - note = " (golden)"
            }
            - 2026-08-15 {
                - note = " (golden)"
            }
            - 2026-08-16 {
                - note = " (golden)"
            }
            - 2026-08-17 {
                - note = " (golden)"
            }
            - 2026-08-18 {
                - note = " (golden)"
            }
            - 2026-08-19 {
                - note = " (golden)"
            }
            - 2026-08-20 {
                - note = " (golden)"
            }
            - 2026-08-21 {
                - note = " (golden)"
            }
            - 2026-08-22 {
                - note = " (golden)"
            }
            - 2026-08-23 {
                - note = " (golden)"
            }
            - 2026-08-24 {
                - note = " (golden)"
            }
            - 2026-08-25 {
                - note = " (golden)"
            }
            - 2026-08-26 {
                - note = " (golden)"
            }
            - 2026-08-27 {
                - note = " (golden)"
            }
            - 2026-08-28 {
                - note = " (golden)"
            }
            - 2026-08-29 {
                - note = " (golden)"
            }
            - 2026-08-30 {
                - note = " (golden)"
            }
            - 2026-08-31 {
                - note = " (golden)"
            }
            - 2026-09-01 {
                - note = " (golden)"
            }
            - 2026-09-02 {
                - note = " (golden)"
            }
            - 2026-09-03 {
                - note = " (golden)"
            }
            - 2026-09-04 {
                - note = " (golden)"
            }
            - 2026-09-05 {
                - note = " (golden)"
            }
            - 2026-09-06 {
                - note = " (golden)"
            }
            - 2026-09-07 {
                - note = " (golden)"
            }
            - 2026-09-08 {
                - note = " (golden)"
            }
            - 2026-09-09 {
                - note = " (golden)"
            }
            - 2026-09-10 {
                - note = " (golden)"
            }
            - 2026-09-11 {
                - note = " (golden)"
            }
            - 2026-09-12 {
                - note = " (golden)"
            }
            - 2026-09-13 {
                - note = " (golden)"
            }
            - 2026-09-14 {
                - note = " (golden)"
            }
            - 2026-09-15 {
                - note = " (golden)"
            }
            - 2026-09-16 {
                - note = " (golden)"
            }
            - 2026-09-17 {
                - note = " (golden)"
            }
            - 2026-09-18 {
                - note = " (golden)"
            }
            - 2026-09-19 {
                - note = " (golden)"
            }
            - 2026-09-20 {
                - note = " (golden)"
            }
            - 2026-09-21 {
                - note = " (golden)"
            }
            - 2026-09-22 {
                - note = " (golden)"
            }
            - 2026-09-23 {
                - note = " (golden)"
            }
            - 2026-09-24 {
                - note = " (golden)"
            }
            - 2026-09-25 {
                - note = " (golden)"
            }
            - 2026-09-26 {
                - note = " (golden)"
            }
            - 2026-09-27 {
                - note = " (golden)"
            }
            - 2026-09-28 {
                - note = " (golden)"
            }
            - 2026-09-29 {
                - note = " (golden)"
            }
            - 2026-09-30 {
                - note = " (golden)"
            }
            - 2026-10-01 {
                - note = " (golden)"
            }
            - 2026-10-02 {
                - note = " (golden)"
            }
            - 2026-10-03 {
                - note = " (golden)"
            }
            - 2026-10-04 {
                - note = " (golden)"
            }
            - 2026-10-05 {
                - note = " (golden)"
            }
            - 2026-10-06 {
                - note = " (golden)"
            }
            - 2026-10-07 {
                - note = " (golden)"
            }
            - 2026-10-08 {
                - note = " (golden)"
            }
            - 2026-10-09 {
                - note = " (golden)"
            }
            - 2026-10-10 {
                - note = " (golden)"
            }
            - 2026-10-11 {
                - note = " (golden)"
            }
            - 2026-10-12 {
                - note = " (golden)"
            }
            - 2026-10-13 {
                - note = " (golden)"
            }
            - 2026-10-14 {
                - note = " (golden)"
            }
            - 2026-10-15 {
                - note = " (golden)"
            }
            - 2026-10-16 {
                - note = " (golden)"
            }
            - 2026-10-17 {
                - note = " (golden)"
            }
            - 2026-10-18 {
                - note = " (golden)"
            }
            - 2026-10-19 {
                - note = " (golden)"
            }
            - 2026-10-20 {
                - note = " (golden)"
            }
            - 2026-10-21 {
                - note = " (golden)"
            }
            - 2026-10-22 {
                - note = " (golden)"
            }
            - 2026-10-23 {
                - note = " (golden)"
            }
            - 2026-10-24 {
                - note = " (golden)"
            }
            - 2026-10-25 {
                - note = " (golden)"
            }
            - 2026-10-26 {
                - note = " (golden)"
            }
            - 2026-10-27 {
                - note = " (golden)"
            }
            - 2026-10-28 {
                - note = " (golden)"
            }
            - 2026-10-29 {
                - note = " (golden)"
            }
            - 2026-10-30 {
                - note = " (golden)"
            }
            - 2026-10-31 {
                - note = " (golden)"
            }
            - 2026-11-01 {
                - note = " (golden)"
            }
            - 2026-11-02 {
                - note = " (golden)"
            }
            - 2026-11-03 {
                - note = " (golden)"
            }
            - 2026-11-04 {
                - note = " (golden)"
            }
            - 2026-11-05 {
                - note = " (golden)"
            }
            - 2026-11-06 {
                - note = " (golden)"
            }
            - 2026-11-07 {
                - note = " (golden)"
            }
            - 2026-11-08 {
                - note = " (golden)"
            }
            - 2026-11-09 {
                - note = " (golden)"
            }
            - 2026-11-10 {
                - note = " (golden)"
            }
            - 2026-11-11 {
                - note = " (golden)"
            }
            - 2026-11-12 {
                - note = " (golden)"
            }
            - 2026-11-13 {
                - note = " (golden)"
            }
            - 2026-11-14 {
                - note = " (golden)"
            }
            - 2026-11-15 {
                - note = " (golden)"
            }
            - 2026-11-16 {
                - note = " (golden)"
            }
            - 2026-11-17 {
                - note = " (golden)"
            }
            - 2026-11-18 {
                - note = " (golden)"
            }
            - 2026-11-19 {
                - note = " (golden)"
            }
            - 2026-11-20 {
                - note = " (golden)"
            }
            - 2026-11-21 {
                - note = " (golden)"
            }
            - 2026-11-22 {
                - note = " (golden)"
            }
            - 2026-11-23 {
                - note = " (golden)"
            }
            - 2026-11-24 {
                - note = " (golden)"
            }
            - 2026-11-25 {
                - note = " (golden)"
            }
            - 2026-11-26 {
                - note = " (golden)"
            }
            - 2026-11-27 {
                - note = " (golden)"
            }
            - 2026-11-28 {
                - note = " (golden)"
            }
            - 2026-11-29 {
                - note = " (golden)"
            }
            - 2026-11-30 {
                - note = " (golden)"
            }
            - 2026-12-01 {
                - note = " (golden)"
            }
            - 2026-12-02 {
                - note = " (golden)"
            }
            - 2026-12-03 {
                - note = " (golden)"
            }
            - 2026-12-04 {
                - note = " (golden)"
            }
            - 2026-12-05 {
                - note = " (golden)"
            }
            - 2026-12-06 {
                - note = " (golden)"
            }
            - 2026-12-07 {
                - note = " (golden)"
            }
            - 2026-12-08 {
                - note = " (golden)"
            }
            - 2026-12-09 {
                - note = " (golden)"
            }
            - 2026-12-10 {
                - note = " (golden)"
            }
            - 2026-12-11 {
                - note = " (golden)"
            }
            - 2026-12-12 {
                - note = " (golden)"
            }
            - 2026-12-13 {
                - note = " (golden)"
            }
            - 2026-12-14 {
                - note = " (golden)"
            }
            - 2026-12-15 {
                - note = " (golden)"
            }
            - 2026-12-16 {
                - note = " (golden)"
            }
            - 2026-12-17 {
                - note = " (golden)"
            }
            - 2026-12-18 {
                - note = " (golden)"
            }
            - 2026-12-19 {
                - note = " (golden)"
            }
            - 2026-12-20 {
                - note = " (golden)"
            }
            - 2026-12-21 {
                - note = " (golden)"
            }
            - 2026-12-22 {
                - note = " (golden)"
            }
            - 2026-12-23 {
                - note = " (golden)"
            }
            - 2026-12-24 {
                - note = " (golden)"
            }
            - 2026-12-25 {
                - note = " (golden)"
            }
            - 2026-12-26 {
                - note = " (golden)"
            }
            - 2026-12-27 {
                - note = " (golden)"
            }
            - 2026-12-28 {
                - note = " (golden)"
            }
            - 2026-12-29 {
                - note = " (golden)"
            }
            - 2026-12-30 {
                - note = " (golden)"
            }
            - 2026-12-31 {
                - note = " (golden)"
            }
        }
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
        calendar Next (of="../Days", from=$(today()), to=$(date_add_days(today(), 13)), hidden=true)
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

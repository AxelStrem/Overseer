<tasks/tasks_template.os/tasks> tasks {
    - header = "# Tasks (golden)"
    - Open {
        - {
            - added = "2026-08-10T19:00:00+00:00"
            - rule = "kitchen_floor (golden)"
            - deadline = "2026-01-02T12:00:00+00:00"
            - labels = ""
            - title = "Wash the kitchen floor (golden)"
            - difficulty = 26
            - announced = true
            - base_priority = 6
            - priority_gain = 3.5
            - description = " (golden)"
            - comment = " (golden)"
        }
        - {
            - added = "golden"
        }
    }
    - rules_header = "## Rules (golden)"
    - Rules {
        - {
            - handle = "water_plants (golden)"
            - labels = ""
            - title = "Water the plants (golden)"
            - mode = "interval (golden)"
            - difficulty = 11
            - description = " (golden)"
            - active = false
            - after = "kitchen_floor (golden)"
            - weekday = 2
            - day = 2
            - month = 2
            - at_hour = 1
            - at_minute = 1
            - due_in_hours = 0.5
            - due_hour = 1
            - due_minute = 1
            - when_open = "skip (golden)"
            - last_created = "1970-01-01T01:00:00+00:00"
            - interval_days = 4
            - interval_hours = 0.5
            - base_priority = 6
            - priority_gain = 1.5
        }
        - {
            - handle = "make_bed (golden)"
            - labels = ""
            - title = "Make the bed (golden)"
            - mode = "daily (golden)"
            - difficulty = 4
            - description = " (golden)"
            - active = false
            - base_priority = 21
            - priority_gain = 5.5
            - interval_days = 8
            - interval_hours = 0.5
            - after = " (golden)"
            - weekday = 2
            - day = 2
            - month = 2
            - at_hour = 1
            - at_minute = 1
            - due_in_hours = 0.5
            - due_hour = 1
            - due_minute = 1
            - when_open = "skip (golden)"
            - last_created = "1970-01-01T01:00:00+00:00"
        }
        - {
            - handle = "bins (golden)"
            - labels = ""
            - title = "Take the bins out (golden)"
            - mode = "weekly (golden)"
            - weekday = 3
            - day = 2
            - month = 2
            - at_hour = 1
            - at_minute = 1
            - due_in_hours = 0.5
            - due_hour = 1
            - due_minute = 1
            - when_open = "skip (golden)"
            - last_created = "1970-01-01T01:00:00+00:00"
            - difficulty = 6
            - description = " (golden)"
            - active = false
            - base_priority = 41
            - priority_gain = 20.5
            - interval_days = 8
            - interval_hours = 0.5
            - after = " (golden)"
        }
        - {
            - handle = "rent (golden)"
            - labels = ""
            - title = "Pay the rent (golden)"
            - mode = "monthly (golden)"
            - day = 2
            - month = 2
            - at_hour = 1
            - at_minute = 1
            - due_in_hours = 0.5
            - due_hour = 1
            - due_minute = 1
            - when_open = "skip (golden)"
            - last_created = "1970-01-01T01:00:00+00:00"
            - difficulty = 6
            - description = " (golden)"
            - active = false
            - base_priority = 61
            - priority_gain = 30.5
            - interval_days = 8
            - interval_hours = 0.5
            - after = " (golden)"
            - weekday = 2
        }
        - {
            - handle = "golden"
        }
    }
    - history_header = "## Done (golden)"
    list History {
        - { }
    }
    - labels_header = "## Tags (golden)"
    list Labels {
        - {
            - tag = "golden"
        }
    }
}

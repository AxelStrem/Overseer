<tasks/tasks_template.os/tasks> tasks {
    - Open {
        - {
            - added = "2026-08-04T09:00:00Z"
            - title = "Move the plants to bigger pots"
            - labels = "chores"
            - description = "strawberries, peppers, rosemary"
            - difficulty = 40
            - base_priority = 10
            - priority_gain = 2
        }
        - {
            - added = "2026-08-10T18:00:00Z"
            - rule = "kitchen_floor"
            - labels = "chores"
            - title = "Wash the kitchen floor"
            - difficulty = 25
            - base_priority = 5
            - priority_gain = 3
        }
    }
    - Rules {
        - {
            - handle = "kitchen_floor"
            - labels = "chores"
            - title = "Wash the kitchen floor"
            - mode = "interval"
            - difficulty = 25
            - interval_days = 10
            - base_priority = 5
            - priority_gain = 3
        }
        - {
            - handle = "water_plants"
            - labels = "chores"
            - title = "Water the plants"
            - mode = "interval"
            - difficulty = 10
            - after = "kitchen_floor"
            - interval_days = 3
            - base_priority = 5
            - priority_gain = 1
        }
        - {
            - handle = "make_bed"
            - labels = "chores"
            - title = "Make the bed"
            - mode = "daily"
            - difficulty = 3
            - base_priority = 20
            - priority_gain = 5
        }
        - {
            - handle = "bins"
            - labels = "chores"
            - title = "Take the bins out"
            - mode = "weekly"
            - weekday = 2
            - difficulty = 5
            - base_priority = 40
            - priority_gain = 20
        }
        - {
            - handle = "rent"
            - labels = "admin"
            - title = "Pay the rent"
            - mode = "monthly"
            - day = 1
            - difficulty = 5
            - base_priority = 60
            - priority_gain = 30
        }
    }
}

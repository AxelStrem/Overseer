div ActionFeatureTest (layout = vertical, spacing=8) {
    // Counter demo
    int counter = 0
    button increment (label="Increment") { on click { inc(path="../counter", by=1) } }

    div (hidden=true) { // Template for tasks (hidden so it doesn't render)
        div Task {
            string id (hidden=true) = ""
            string title = ""
        }
    }

    // Template-based list with key identity
    list Tasks (entry=<Task>, key="id", spacing=4) {
        - Task { id = "x1" title = "First" }
        - Task { id = "b"  title = "Second" }
        - Task { id = "c"  title = "Third" }
    }

    // Actions to test list mutations
    button ensure_a1 (label="Ensure A1 in Tasks") {
        on click { ensure_in_list(list="/ActionFeatureTest/Tasks", key-field="id", key-value="a1", template="<Task>") }
    }

    button remove_x1 (label="Remove x1 from Tasks") {
        on click { remove(list="/ActionFeatureTest/Tasks", key-field="id", key-value="x1") }
    }

    button move_b_front (label="Move 'b' to front") {
        on click { move(from="/ActionFeatureTest/Tasks", key-field="id", key-value="b", at=0) }
    }

    button append_blank (label="Append blank Task") {
        on click { append(list="/ActionFeatureTest/Tasks", template="<Task>") }
    }

    // Sorting demos
    button sort_title_asc (label="Sort Tasks by Title (A→Z)") {
        on click { sort(list="/ActionFeatureTest/Tasks", by=$(|x| x/title), order="asc") }
    }

    button sort_title_desc (label="Sort Tasks by Title (Z→A)") {
        on click { sort(list="/ActionFeatureTest/Tasks", by=$(|x| x/title), order="desc") }
    }

    // Simple value list
    list Names (entry=string, spacing=4) {
        - "Eve"
    }
    button append_name (label="Append 'Alice'") {
        on click { append(list="/ActionFeatureTest/Names", value="Alice") }
    }
}

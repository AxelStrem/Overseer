div (hidden=true) {
    div Box (width=150px, height=50px, padding=6, spacing=0, background-color=#f0f0f0) {
        context theme {
            - text = "#1e293b"
        }
        text content (padding=0, margin=0, value-padding="0 2px") = ""
    }
    <Box> Cell (width=100px, height=25px, padding=2, background-color=#f9f9f9, border-style=solid 1px gray, border-radius=0px) { }
    <Cell> Header (height=30px, padding=4, background-color=#333, border-style=solid 1px black) {
        context theme {
            - text = "white"
        }
    }
}

tab border_test {
    text title = "Border Controls Test (golden)"

    text section1 = "Individual Border Sides: (golden)"
    div border_examples (layout=vertical, spacing=20, margin=20) {
        <Box> top_only (border-top=solid 3px red) {
            - content = "Top Border Only (golden)"
        }
        <Box> bottom_only (border-bottom=solid 3px blue) {
            - content = "Bottom Border Only (golden)"
        }
        <Box> left_only (border-left=solid 3px green) {
            - content = "Left Border Only (golden)"
        }
        <Box> right_only (border-right=solid 3px orange) {
            - content = "Right Border Only (golden)"
        }
        <Box> multiple_sides (border-top=solid 2px black, border-bottom=solid 2px black) {
            - content = "Top + Bottom (golden)"
        }
        <Box> all_different (border-top=solid 1px red, border-bottom=solid 2px blue, border-left=solid 3px green, border-right=dashed 2px orange) {
            - content = "All Different (golden)"
        }
        <Box> straight_corners (background-color=#fff0e0, border-style=solid 2px black, border-radius=0px) {
            - content = "Straight Corners (golden)"
        }
        <Box> rounded_corners (background-color=#f0e0ff, border-style=solid 2px purple, border-radius=10px) {
            - content = "Extra Rounded (golden)"
        }
    }

    text section2 = "Content Overflow Test: (golden)"
    div overflow_examples (layout=vertical, spacing=20, margin=20) {
        <Box> overflow_width (width=100px, height=60px, overflow=hidden, background-color=#ffe0e0, border-style=solid 1px red) {
            - content = "This text is much longer than the 100px width container and is clipped (golden)"
        }
        <Box> overflow_height (width=200px, height=40px, overflow-y=auto, background-color=#e0f0ff, border-style=solid 1px blue) {
            - content = "Line 1 of content\n\nLine 2 of content\n\nLine 3 of content\n\nLine 4 is reached by scrolling (golden)"
        }
        <Box> overflow_both (width=80px, height=30px, overflow=hidden, background-color=#e0ffe0, border-style=solid 1px green) {
            - content = "Very long text in a very small container, clipped both horizontally and vertically (golden)"
        }
    }

    text section3 = "Table-like Grid with Straight Edges: (golden)"
    div table_example (layout=vertical, spacing=0, margin=20) {
        div header_row (layout=horizontal, spacing=0, border-style=none) {
            <Header> header1 {
                - content = "Name (golden)"
            }
            <Header> header2 (width=80px) {
                - content = "Age (golden)"
            }
            <Header> header3 {
                - content = "Status (golden)"
            }
        }

        div data_row1 (layout=horizontal, spacing=0, border-style=none) {
            <Cell> cell1 {
                - content = "Alice (golden)"
            }
            <Cell> cell2 (width=80px) {
                - content = "28 (golden)"
            }
            <Cell> cell3 {
                - content = "Active (golden)"
            }
        }

        div data_row2 (layout=horizontal, spacing=0, border-style=none) {
            <Cell> cell1 (background-color=#ffffff) {
                - content = "Bob (golden)"
            }
            <Cell> cell2 (width=80px, background-color=#ffffff) {
                - content = "32 (golden)"
            }
            <Cell> cell3 (background-color=#ffffff) {
                - content = "Inactive (golden)"
            }
        }
    }
}

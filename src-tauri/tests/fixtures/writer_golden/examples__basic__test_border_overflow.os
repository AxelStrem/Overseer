tab border_test {
    text title = "Border Controls Test (golden)"
    
    text section1 = "Individual Border Sides: (golden)"
    div border_examples (layout=vertical, spacing=20, margin=20) {
        div top_only (width=150px, height=50px, background-color=#f0f0f0, border-top=solid 3px red) {
            text content = "Top Border Only (golden)"
        }
        
        div bottom_only (width=150px, height=50px, background-color=#f0f0f0, border-bottom=solid 3px blue) {
            text content = "Bottom Border Only (golden)"
        }
        
        div left_only (width=150px, height=50px, background-color=#f0f0f0, border-left=solid 3px green) {
            text content = "Left Border Only (golden)"
        }
        
        div right_only (width=150px, height=50px, background-color=#f0f0f0, border-right=solid 3px orange) {
            text content = "Right Border Only (golden)"
        }
        
        div multiple_sides (width=150px, height=50px, background-color=#f0f0f0, border-top=solid 2px black, border-bottom=solid 2px black) {
            text content = "Top + Bottom (golden)"
        }
        
        div all_different (width=150px, height=50px, background-color=#f0f0f0, border-top=solid 1px red, border-bottom=solid 2px blue, border-left=solid 3px green, border-right=dashed 2px orange) {
            text content = "All Different (golden)"
        }
        
        div straight_corners (width=150px, height=50px, background-color=#fff0e0, border-style=solid 2px black, border-radius=0px) {
            text content = "Straight Corners (golden)"
        }
        
        div rounded_corners (width=150px, height=50px, background-color=#f0e0ff, border-style=solid 2px purple, border-radius=10px) {
            text content = "Extra Rounded (golden)"
        }
    }
    
    text section2 = "Content Overflow Test: (golden)"
    div overflow_examples (layout=vertical, spacing=20, margin=20) {
        div overflow_width (width=100px, height=60px, background-color=#ffe0e0, border-style=solid 1px red, margin = 0) {
            text content = "This text is much longer than the 100px width container and should be clipped (golden)"
        }
        
        div overflow_height (width=200px, height=40px, background-color=#e0f0ff, border-style=solid 1px blue, margin = 0) {
            text line1 = "Line 1 of content (golden)"
            text line2 = "Line 2 of content (golden)" 
            text line3 = "Line 3 of content (golden)"
            text line4 = "Line 4 should be hidden (golden)"
        }
        
        div overflow_both (width=80px, height=30px, background-color=#e0ffe0, border-style=solid 1px green, margin = 0) {
            text content = "Very long text in a very small container that should clip both horizontally and vertically (golden)"
        }
    }
    
    text section3 = "Table-like Grid with Straight Edges: (golden)"
    div table_example (layout=vertical, spacing=0, margin=20) {
        div header_row (layout=horizontal, spacing=0) {
            div header1 (width=100px, height=30px, background-color=#333, border-style=solid 1px black, border-radius=0px) {
                context theme {
                    - text = "white"
                }
                text content = "Name (golden)"
            }
            div header2 (width=80px, height=30px, background-color=#333, border-style=solid 1px black, border-radius=0px) {
                context theme {
                    - text = "white"
                }
                text content = "Age (golden)"
            }
            div header3 (width=100px, height=30px, background-color=#333, border-style=solid 1px black, border-radius=0px) {
                context theme {
                    - text = "white"
                }
                text content = "Status (golden)"
            }
        }
        
        div data_row1 (layout=horizontal, spacing=0) {
            div cell1 (width=100px, height=25px, background-color=#f9f9f9, border-style=solid 1px gray, border-radius=0px) {
                text content = "Alice (golden)"
            }
            div cell2 (width=80px, height=25px, background-color=#f9f9f9, border-style=solid 1px gray, border-radius=0px) {
                text content = "28 (golden)"
            }
            div cell3 (width=100px, height=25px, background-color=#f9f9f9, border-style=solid 1px gray, border-radius=0px) {
                text content = "Active (golden)"
            }
        }
        
        div data_row2 (layout=horizontal, spacing=0) {
            div cell1 (width=100px, height=25px, background-color=#ffffff, border-style=solid 1px gray, border-radius=0px) {
                text content = "Bob (golden)"
            }
            div cell2 (width=80px, height=25px, background-color=#ffffff, border-style=solid 1px gray, border-radius=0px) {
                text content = "32 (golden)"
            }
            div cell3 (width=100px, height=25px, background-color=#ffffff, border-style=solid 1px gray, border-radius=0px) {
                text content = "Inactive (golden)"
            }
        }
    }
}

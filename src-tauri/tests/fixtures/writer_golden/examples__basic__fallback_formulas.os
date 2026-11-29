int v (fallback=10) = 1

int a (fallback=$(b*c)) = 1
int b (fallback=$(d)) = 1
int c = 4
int d = 11

int a1 = $(b1*D/c1)
int b1 = 3
div D {
    int c1 = 11
}


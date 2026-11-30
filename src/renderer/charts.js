import {
    Chart, CategoryScale, LinearScale, PointElement, LineElement, LineController, ArcElement,
    PieController, DoughnutController, BarElement, BarController, Title, Tooltip, Legend
} from 'chart.js'
import { DEBUG_MODE, textWithoutIcons } from './shared.js'

// Register Chart.js components
Chart.register(
    CategoryScale,
    LinearScale,
    PointElement,
    LineElement,
    LineController,
    // A chart that says `kind="pie"` draws slices instead of a line. Chart.js only knows the
    // controllers that are registered, and an unregistered one fails at draw time rather than
    // at configuration - so these belong here even though most charts are lines.
    ArcElement,
    PieController,
    DoughnutController,
    // A chart that says `kind="bar"` draws its figures against a limit each - see the branch
    // in `createChartElement`. Same reason these are listed: unregistered fails at draw time.
    BarElement,
    BarController,
    Title,
    Tooltip,
    Legend
);

// Charts, drawn with Chart.js.
// These are methods of OverseerRenderer: renderer.js installs them on its prototype.
export class ChartMethods {
    // The figures a bar or pie chart draws, in its plots' order: one for a plot of its own, and
    // one per entry for a plot reading a list, whose figures the resolver worked out into
    // `_computed_bars`. A figure the entry does not give falls back to the plot's own, so a
    // plot can give every bar one colour or one limit.
    chartFigures(plots) {
        const number = (plot, key) => {
            const raw = this.getParameterValue(plot, '_computed_' + key)
            return Number(raw !== undefined && raw !== null ? raw : this.getParameterValue(plot, key))
        }
        const figures = []
        // A chart is drawn on a canvas, which holds only text: a label's icons, such as a tag's
        // `<icon=bug> wrong`, are left out rather than printed as markup.
        const words = (v) => (v === undefined || v === null ? v : textWithoutIcons(v) || undefined)
        for (const plot of plots) {
            const suffix = (this.getParameterValue(plot, 'suffix') || '').toString()
            const own = words(this.getParameterValue(plot, 'label'))
            const plain = (v) => (typeof v === 'string' && v.trim().startsWith('|') ? undefined : v)
            const barsJson = this.getParameterValue(plot, '_computed_bars')
            if (barsJson) {
                let bars = []
                try { bars = JSON.parse(barsJson) } catch (_) { bars = [] }
                if (!Array.isArray(bars)) bars = []
                for (const bar of bars) {
                    figures.push({
                        amount: Number(bar.amount),
                        limit: Number(bar.limit),
                        label: words(bar.label) || plain(own) || plot.name,
                        color: bar.color || plain(this.getParameterValue(plot, 'color')),
                        suffix,
                    })
                }
                continue
            }
            figures.push({
                amount: number(plot, 'amount'),
                limit: number(plot, 'limit'),
                label: own || plot.name,
                color: this.getParameterValue(plot, 'color'),
                suffix,
            })
        }
        return figures
    }

    createChartElement(node) {
        const container = document.createElement('div')
        container.className = 'overseer-chart'
        // Placed above the chart, as any popup is where there is room, so it stays clear of the
        // chart's own tooltips for its points.
        this.sayOnHover(container, node, textWithoutIcons(this.getParameterValue(node, 'label') || ''),
            { fromContext: false })
        
        // Create canvas for Chart.js
        const canvas = document.createElement('canvas')
        container.appendChild(canvas)
        
        // Size handling - support width/height parameters.
        //
        // Through the css converter: `260px` reaches here as { Pixels: 260 }, which the size
        // parser below turns into "[object Object]" and quietly discards in favour of the
        // container's width. Percentages happen to arrive as strings, which is why charts sized
        // that way have always worked and ones sized in pixels never did.
        const asCss = (v) => (v === null || v === undefined ? v : this.convertCssSizeValue(v))
        const rawW = asCss(this.getParameterValue(node, 'width'))
        const rawH = asCss(this.getParameterValue(node, 'height'))
        const rawAR = this.getParameterValue(node, 'aspect-ratio')
        
        const parseAspectRatio = (v) => {
            if (v === null || v === undefined) return null
            if (typeof v === 'number') return v > 0 ? Number(v) : null
            const s = String(v).trim()
            if (!s) return null
            // Formats: "16:9", "4/3", "1.777", "1:1"
            if (s.includes(':') || s.includes('/')) {
                const sep = s.includes(':') ? ':' : '/'
                const [a, b] = s.split(sep)
                const na = parseFloat(a), nb = parseFloat(b)
                if (!isNaN(na) && !isNaN(nb) && nb > 0) return na / nb
                return null
            }
            const n = parseFloat(s)
            return isNaN(n) || n <= 0 ? null : n
        }
        
        const aspect = parseAspectRatio(rawAR) // width/height
        
        const parseDim = (raw, parentPx, fallback) => {
            if (raw === null || raw === undefined) return fallback
            if (typeof raw === 'number') return Math.max(10, Math.floor(raw))
            const s = String(raw).trim()
            if (s.endsWith('%')) {
                const p = parseFloat(s.slice(0, -1))
                if (!isNaN(p)) return Math.max(10, Math.floor((parentPx * p) / 100))
            }
            const n = parseInt(s, 10)
            return isNaN(n) ? fallback : Math.max(10, n)
        }
        
        let width = 400, height = 200
        
        const computeSize = () => {
            // Use the container's content box as the reference for percentage sizes
            const rect = container.getBoundingClientRect()
            const parentW = container.parentElement ? container.parentElement.clientWidth : 0
            const viewportW = Math.max(document.documentElement.clientWidth || 0, window.innerWidth || 0)
            const pw = Math.max(10, Math.floor(container.clientWidth || parentW || rect.width || viewportW || 0))
            const phMeasured = Math.max(0, Math.floor(container.clientHeight || rect.height || 0))
            
            width = parseDim(rawW, pw, pw || 400)
            const defaultH = aspect ? Math.max(10, Math.round(width / aspect)) : Math.max(200, Math.round(width * 0.5))
            
            // If height is %, but parent height is 0/unknown, fall back to aspect/default
            const isPercentH = typeof rawH === 'string' && rawH.trim().endsWith('%')
            if (rawH === null || rawH === undefined) {
                height = defaultH
            } else if (isPercentH && phMeasured <= 1) {
                height = defaultH
            } else {
                height = parseDim(rawH, phMeasured, defaultH)
            }
            
            // Cap width to container (avoid overflow on 100%) and enforce a sensible floor
            width = Math.max(50, Math.min(width, pw))
            // Only cap height if we have a measurable container height (non-zero)
            if (phMeasured > 1) height = Math.max(50, Math.min(height, phMeasured))
            else height = Math.max(50, height)
            
            // Set CSS size
            canvas.style.width = width + 'px'
            canvas.style.height = height + 'px'
        }
        
        computeSize()

        // A chart given a size in pixels keeps it. The stylesheet stretches a canvas to its
        // container, which is right for a chart that owns a row and wrong for one placed beside
        // other things: in a horizontal group the container has no width of its own, so it
        // collapses and takes the chart with it - a bordered box with nothing in it.
        const isPixelSize = (v) => v !== null && v !== undefined && !String(v).trim().endsWith('%')

        // A height in percent is a share of what the chart stands in - beside a list, the list's
        // height. The box takes the height and the canvas follows the box, lying over it, so the
        // drawing never holds the box open: a canvas in the flow would keep the row as tall as it
        // once was after the list beside it got shorter. In a row, whose height comes only from
        // its tallest member, a percentage never resolves, so there the stylesheet stretches the
        // chart to the row instead.
        const isPercent = (v) => v !== null && v !== undefined && String(v).trim().endsWith('%')
        if (isPercent(rawH)) container.classList.add('fills')

        if (isPixelSize(rawW) || isPixelSize(rawH)) {
            container.classList.add('sized')
            container.style.flex = '0 0 auto'
            if (isPixelSize(rawW)) container.style.width = width + 'px'
            if (isPixelSize(rawH)) container.style.height = height + 'px'
        }

        // Get plot children
        const plotsAll = (node.children || []).filter(c => (c.node_type||'').toLowerCase() === 'plot')

        // A pie is a different shape of question: not a series over an axis, but a handful of
        // parts of one whole. Each plot contributes a single `amount` and its own colour, and
        // the axes and domains below have nothing to say about it.
        const kind = (this.getParameterValue(node, 'kind') || 'line').toString().toLowerCase()
        if (kind === 'pie' || kind === 'doughnut') {
            const labels = []
            const values = []
            const colors = []
            for (const { amount, label, color } of this.chartFigures(plotsAll)) {
                if (!isFinite(amount) || amount <= 0) continue
                labels.push(label || 'Slice')
                values.push(amount)
                colors.push(this.convertColorValue(color || '#4A90E2'))
            }
            if (values.length === 0) return container

            const pie = new Chart(canvas, {
                type: kind,
                data: {
                    labels,
                    datasets: [{ data: values, backgroundColor: colors, borderWidth: 0 }],
                },
                options: {
                    responsive: true,
                    maintainAspectRatio: false,
                    plugins: {
                        legend: { display: true, position: 'right', labels: { usePointStyle: true, boxWidth: 8 } },
                        tooltip: {
                            callbacks: {
                                // The number itself is rarely the point; the share is.
                                label: (item) => {
                                    const total = values.reduce((a, b) => a + b, 0)
                                    const share = total > 0 ? Math.round((item.parsed / total) * 100) : 0
                                    return `${item.label}: ${Math.round(item.parsed)} (${share}%)`
                                },
                            },
                        },
                    },
                },
            })
            canvas._chartInstance = pie
            container._chartInstance = pie
            return container
        }

        // A bar chart against a limit. Not a series and not parts of a whole: a handful of
        // figures that are each supposed to stay under a number of their own.
        //
        // The bars are normalised, so what is drawn is the *share of the limit used* rather than
        // the figure itself. That is the whole point of it: salt in grams and caffeine in
        // milligrams differ by a factor of a thousand, and on a shared axis the salt bar is
        // invisible and the chart says nothing. Against their own limits they are comparable,
        // and the limit line is the one thing worth reading - a bar over it is over it, whatever
        // the units were.
        //
        // The real figures are kept for the tooltip, because "84% of the salt you are allowed"
        // is the reading and "4.2 g of 5 g" is the fact behind it.
        if (kind === 'bar') {
            const figures = this.chartFigures(plotsAll)
            const limited = ({ limit }) => isFinite(limit) && limit > 0
            const round = (n) => (Math.abs(n) >= 100 ? Math.round(n) : Math.round(n * 10) / 10)
            const quiet = { grid: { display: false }, ticks: { font: { size: 10 } } }

            // A chart where no plot gives a limit is a distribution - days in each weight
            // bracket - and its figures share one unit, so they are drawn as they are, on an axis
            // in that unit, with no line and nothing over. A chart where any plot gives a limit
            // stays the chart of shares below.
            if (!figures.some(limited)) {
                const shown = figures.filter(({ amount }) => isFinite(amount))
                if (shown.length === 0) return container
                // A plot's figures share its suffix; the axis takes the first, as a chart that
                // mixes units on one axis has no single right one.
                const suffix = shown[0].suffix
                const counts = new Chart(canvas, {
                    type: 'bar',
                    data: {
                        labels: shown.map(({ label }) => label || 'Bar'),
                        datasets: [{
                            data: shown.map(({ amount }) => amount),
                            backgroundColor: shown.map(({ color }) => this.convertColorValue(color || '#4A90E2')),
                            borderWidth: 0,
                        }],
                    },
                    options: {
                        responsive: true,
                        maintainAspectRatio: false,
                        scales: {
                            x: quiet,
                            y: {
                                beginAtZero: true,
                                grid: { display: false },
                                ticks: {
                                    font: { size: 10 },
                                    // Whole figures - counts - get whole steps, not "0.5 d".
                                    ...(shown.every(({ amount }) => Number.isInteger(amount)) ? { precision: 0 } : {}),
                                    callback: (value) => `${value}${suffix}`,
                                },
                            },
                        },
                        plugins: {
                            legend: { display: false },
                            tooltip: {
                                callbacks: {
                                    label: (item) => {
                                        const fact = shown[item.dataIndex]
                                        return fact ? `${item.label}: ${round(fact.amount)}${fact.suffix}` : item.label
                                    },
                                },
                            },
                        },
                    },
                })
                canvas._chartInstance = counts
                container._chartInstance = counts
                return container
            }

            const labels = []
            const shares = []
            const colors = []
            const facts = []
            for (const { amount, limit, label, color, suffix } of figures) {
                // A plot with no limit has nothing to be a share of. Skipped rather than drawn
                // against the others, which would put it on an axis it does not belong to.
                if (!isFinite(amount) || !limited({ limit })) continue
                const share = amount / limit
                labels.push(label || 'Bar')
                shares.push(share)
                // Over the limit is the thing the chart exists to show, so it is not left to the
                // reader to compare a bar against a line: it changes colour.
                colors.push(share > 1
                    ? this.convertColorValue('#e63e11')
                    : this.convertColorValue(color || '#4A90E2'))
                facts.push({ amount, limit, suffix })
            }
            if (shares.length === 0) return container

            // How tall to make the axis, which is the one real design decision here.
            //
            // Not simply the tallest bar: on real days the sugar figure reaches four times its
            // limit, and an axis that fits it leaves the other four bars a few pixels high and
            // the limit line down in the noise. Not a fixed ceiling either, or a day when
            // everything came in under would draw five stubs against a line near the top.
            //
            // So: always leave room above the line, always keep the line in the upper half, and
            // stop growing at three times over. A bar past that is clipped, stays red, and says
            // the real figure when pointed at - by then "a lot" is the whole reading anyway.
            const tallest = Math.max(1.5, Math.min(3, Math.max(...shares) * 1.1))

            const bars = new Chart(canvas, {
                type: 'bar',
                data: {
                    labels,
                    datasets: [
                        {
                            data: shares,
                            backgroundColor: colors,
                            borderWidth: 0,
                            order: 2,
                        },
                        {
                            // The limit, as a line across every bar. A dataset rather than an
                            // annotation because the annotation plugin is not loaded, and one
                            // flat dataset says the same thing with nothing new to register.
                            type: 'line',
                            data: labels.map(() => 1),
                            borderColor: 'rgba(230, 62, 17, 0.75)',
                            borderWidth: 1,
                            borderDash: [4, 3],
                            pointRadius: 0,
                            fill: false,
                            order: 1,
                        },
                    ],
                },
                options: {
                    responsive: true,
                    maintainAspectRatio: false,
                    scales: {
                        x: quiet,
                        y: {
                            beginAtZero: true,
                            max: tallest,
                            grid: { display: false },
                            ticks: {
                                font: { size: 10 },
                                // As shares of the limit, since that is what the heights are.
                                callback: (value) => Math.round(value * 100) + '%',
                            },
                        },
                    },
                    plugins: {
                        legend: { display: false },
                        tooltip: {
                            filter: (item) => item.datasetIndex === 0,
                            callbacks: {
                                label: (item) => {
                                    const fact = facts[item.dataIndex]
                                    if (!fact) return item.label
                                    const share = Math.round(item.parsed.y * 100)
                                    return `${item.label}: ${round(fact.amount)}${fact.suffix} of `
                                        + `${round(fact.limit)}${fact.suffix} (${share}%)`
                                },
                            },
                        },
                    },
                },
            })
            canvas._chartInstance = bars
            container._chartInstance = bars
            return container
        }


        
        // Check if we have computed series data
        const hasData = plotsAll.some(plot => {
            const seriesJson = this.getParameterValue(plot, '_computed_series')
            if (!seriesJson) return false
            try {
                const series = JSON.parse(seriesJson)
                return Array.isArray(series) && series.length > 0
            } catch (_) {
                return false
            }
        })
        
        if (!hasData) {
            // Show placeholder when no data is available
            const ctx = canvas.getContext('2d')
            ctx.fillStyle = '#666'
            ctx.font = '14px system-ui, Arial'
            ctx.fillText('Chart: ' + (node.name || 'Unnamed'), 10, 30)
            ctx.fillText('(no series yet — add plot nodes with source/x/y)', 10, 50)
            this.applyNodeStyles(container, node)
            return container
        }
        
        // Prepare datasets for Chart.js
        const datasets = []
        const allDataPoints = []

        // How a line goes from one point to the next: `straight`, `smooth` or `step`, said by
        // the chart for all its plots or by a plot for itself. Smooth is monotone, so a curve
        // never bulges past the points it joins - a week of the same figure stays flat.
        // `trend` is the one that joins nothing: the points are dots, and a line is fitted to them.
        const chartCurve = this.getParameterValue(node, 'curve')
        const chartSmoothing = this.getParameterValue(node, 'smoothing')

        // What each plot has to draw, read once: the x axis below is laid out from all of them.
        const plotted = []
        for (const plot of plotsAll) {
            const seriesJson = this.getParameterValue(plot, '_computed_series')
            if (!seriesJson) continue
            let series
            try {
                series = JSON.parse(seriesJson)
            } catch (_) {
                continue
            }
            if (!Array.isArray(series) || series.length === 0) continue
            plotted.push({ plot, points: series.map(([x, y]) => ({ x: Number(x), y: Number(y) })) })
        }

        // `x-scale="even"` gives every x the chart has, across its plots, one equal step, so
        // months without a point take no more room than a day between two. The axis Chart.js
        // draws is then one of ranks, and everything that reads it - ticks, tooltips, the
        // domain - goes through these two to get from a real x to its place and back.
        const evenX = (this.getParameterValue(node, 'x-scale') || '').toString().toLowerCase() === 'even'
        const xsInOrder = evenX
            ? [...new Set(plotted.flatMap(p => p.points.map(q => q.x)).filter(Number.isFinite))].sort((a, b) => a - b)
            : []
        const between = (from, to, value) => {
            // Where `value` stands in `from`, which is in order, said in the terms of `to`:
            // in proportion between two neighbours, and past either end at the end's own pace.
            const n = from.length
            if (n === 0) return value
            if (n === 1) return to[0]
            let i = 1
            while (i < n - 1 && from[i] < value) i++
            const span = from[i] - from[i - 1]
            if (span === 0) return to[i - 1]
            return to[i - 1] + (value - from[i - 1]) / span * (to[i] - to[i - 1])
        }
        const ranks = xsInOrder.map((_, i) => i)
        const toAxis = (x) => evenX ? between(xsInOrder, ranks, x) : x
        const fromAxis = (at) => evenX ? between(ranks, xsInOrder, at) : at

        // A line fitted to the points rather than drawn through them: at each place along the
        // plot, a straight line fitted to the nearest `share` of its points, the nearer weighing
        // more (LOESS). One odd day moves it a little; a run of them moves it all the way.
        const trendOf = (points, share) => {
            const sorted = points.filter(p => Number.isFinite(p.x) && Number.isFinite(p.y))
                .sort((a, b) => a.x - b.x)
            const n = sorted.length
            if (n < 3) return []
            const first = sorted[0].x
            const last = sorted[n - 1].x
            if (last === first) return []
            const near = Math.min(n, Math.max(3, Math.ceil(share * n)))
            const places = 80
            const line = []
            for (let i = 0; i <= places; i++) {
                const x0 = first + (last - first) * i / places
                const reach = sorted.map(p => Math.abs(p.x - x0)).sort((a, b) => a - b)[near - 1] * 1.001
                let sw = 0, swx = 0, swy = 0, swxx = 0, swxy = 0
                for (const p of sorted) {
                    const d = reach > 0 ? Math.abs(p.x - x0) / reach : 0
                    if (d >= 1) continue
                    const w = (1 - d ** 3) ** 3
                    const dx = p.x - x0
                    sw += w; swx += w * dx; swy += w * p.y; swxx += w * dx * dx; swxy += w * dx * p.y
                }
                if (sw === 0) continue
                const spread = sw * swxx - swx * swx
                // Points all at one x have no slope to fit: their weighted mean is the answer.
                const y = spread > 1e-9 * sw * swxx
                    ? (swy * swxx - swx * swxy) / spread
                    : swy / sw
                line.push({ x: x0, y })
            }
            return line
        }
        const curveOptions = (curve) => {
            switch ((curve || 'straight').toString().toLowerCase()) {
                case 'smooth': return { tension: 0.4, cubicInterpolationMode: 'monotone', stepped: false }
                case 'step': return { tension: 0, stepped: true }
                default: return { tension: 0, stepped: false }
            }
        }

        for (const { plot, points } of plotted) {
            // Convert series data to Chart.js format. On an even axis a point stands at its
            // rank and keeps its real x in `at`, for the tooltip.
            const data = evenX
                ? points.map(p => ({ x: toAxis(p.x), y: p.y, at: p.x }))
                : points
            allDataPoints.push(...points)

            // Get plot styling
            const color = this.convertColorValue(this.getParameterValue(plot, 'color') || '#4A90E2')
            // A canvas holds only text, so a label's icons are left out of the legend.
            const label = textWithoutIcons(this.getParameterValue(plot, 'label') || '') || plot.name || 'Series'
            const curve = (this.getParameterValue(plot, 'curve') ?? chartCurve ?? '').toString().toLowerCase()

            // A trend is fitted where the points are drawn, so on an even axis to their ranks.
            // Under three points there is nothing to be the trend of, and the plot is straight.
            let trend = []
            if (curve === 'trend') {
                const said = parseFloat(this.getParameterValue(plot, 'smoothing') ?? chartSmoothing)
                trend = trendOf(data, isNaN(said) ? 0.5 : Math.min(1, Math.max(0, said)))
            }

            datasets.push({
                label: label,
                data: data,
                borderColor: color,
                backgroundColor: color + '20', // Add transparency for fill
                borderWidth: 2,
                fill: false,
                ...curveOptions(curve),
                ...(trend.length ? { showLine: false } : {}),
                pointRadius: 3,
                pointHoverRadius: 5
            })
            if (trend.length) {
                // The fitted line is a dataset of its own, since Chart.js draws one line per
                // dataset; `trendOf` names the dots it belongs to, so that the legend and the
                // tooltips below take the two as the one plot they are.
                datasets.push({
                    label: label,
                    data: trend,
                    trendOf: datasets.length - 1,
                    borderColor: color,
                    borderWidth: 2,
                    fill: false,
                    tension: 0.4,
                    cubicInterpolationMode: 'monotone',
                    stepped: false,
                    pointRadius: 0,
                    pointHoverRadius: 0,
                    pointHitRadius: 0
                })
            }
        }
        
        // Determine if X axis looks like time data
        const xValues = allDataPoints.map(p => p.x)
        const xLooksLikeTime = xValues.length > 0 && xValues.every(x => Math.abs(x) > 1e10)
        
        // Get explicit domain bounds if provided
        let xmin = parseFloat(this.getParameterValue(node, 'domain-x-min'))
        let xmax = parseFloat(this.getParameterValue(node, 'domain-x-max'))
        let ymin = parseFloat(this.getParameterValue(node, 'domain-y-min'))
        let ymax = parseFloat(this.getParameterValue(node, 'domain-y-max'))
        
        // If not explicit, try computed bounds
        if (isNaN(xmin)) xmin = parseFloat(this.getParameterValue(node, '_computed_x_min'))
        if (isNaN(xmax)) xmax = parseFloat(this.getParameterValue(node, '_computed_x_max'))
        if (isNaN(ymin)) ymin = parseFloat(this.getParameterValue(node, '_computed_y_min'))
        if (isNaN(ymax)) ymax = parseFloat(this.getParameterValue(node, '_computed_y_max'))
        if (evenX) {
            if (!isNaN(xmin)) xmin = toAxis(xmin)
            if (!isNaN(xmax)) xmax = toAxis(xmax)
        }
        
        // Chart.js configuration
        const config = {
            type: 'line',
            data: {
                datasets: datasets
            },
            options: {
                responsive: true,
                maintainAspectRatio: false,
                interaction: {
                    intersect: false,
                    mode: 'index'
                },
                plugins: {
                    legend: {
                        display: true,
                        position: 'top',
                        labels: {
                            usePointStyle: true,
                            padding: 20,
                            color: '#cccccc',
                            // A plot drawn as a trend is listed once, by its dots.
                            filter: (item, data) => data.datasets[item.datasetIndex].trendOf === undefined
                        },
                        // And a click on it hides or shows its fitted line with it.
                        onClick: (_event, item, legend) => {
                            const chart = legend.chart
                            const shown = chart.isDatasetVisible(item.datasetIndex)
                            chart.data.datasets.forEach((dataset, i) => {
                                if (i === item.datasetIndex || dataset.trendOf === item.datasetIndex) {
                                    chart.setDatasetVisibility(i, !shown)
                                }
                            })
                            chart.update()
                        }
                    },
                    tooltip: {
                        backgroundColor: 'rgba(0, 0, 0, 0.8)',
                        titleColor: '#ffffff',
                        bodyColor: '#ffffff',
                        borderColor: '#333333',
                        borderWidth: 1,
                        // A fitted line has no points of its own to say anything about.
                        filter: (item) => item.dataset.trendOf === undefined,
                        callbacks: {
                            title: function(tooltipItems) {
                                const item = tooltipItems[0]
                                if (!item) return ''
                                const x = item.raw && item.raw.at !== undefined ? item.raw.at : item.parsed.x
                                if (xLooksLikeTime) {
                                    // Format timestamp as readable date
                                    return new Date(x).toLocaleString()
                                }
                                return evenX ? x : (item.label || x)
                            }
                        }
                    }
                },
                scales: {
                    x: {
                        type: 'linear',
                        display: true,
                        title: {
                            display: false
                        },
                        grid: {
                            color: '#333333'
                        },
                        ticks: {
                            color: '#cccccc',
                            // On an even axis a tick stands on a point, and says that point's x.
                            ...(evenX ? { precision: 0 } : {}),
                            callback: function(value) {
                                const x = fromAxis(value)
                                if (xLooksLikeTime) {
                                    // Format timestamp ticks as dates
                                    return new Date(x).toLocaleDateString()
                                }
                                return x
                            }
                        }
                    },
                    y: {
                        type: 'linear',
                        display: true,
                        title: {
                            display: false
                        },
                        grid: {
                            color: '#333333'
                        },
                        ticks: {
                            color: '#cccccc'
                        }
                    }
                }
            }
        }
        
        // Apply explicit bounds if provided
        if (!isNaN(xmin) && !isNaN(xmax)) {
            config.options.scales.x.min = xmin
            config.options.scales.x.max = xmax
        }
        if (!isNaN(ymin) && !isNaN(ymax)) {
            config.options.scales.y.min = ymin
            config.options.scales.y.max = ymax
        }
        
        // Apply chart background color if specified
        const bgColor = this.getParameterValue(node, 'background-color')
        if (bgColor) {
            container.style.backgroundColor = this.convertColorValue(bgColor)
        }
        
        // Animate a chart the first time it appears, and not afterwards.
        //
        // A re-render destroys the Chart.js instance and builds a new one, which replays the
        // entry animation from scratch. That reads as a flourish on load and as a distraction
        // on every subsequent edit - including edits that change nothing the chart plots.
        try {
            const chartKey = Array.isArray(node.__overseer_path)
                ? node.__overseer_path.join('/')
                : (node.name || node.node_type || 'chart')
            if (!this._animatedCharts) this._animatedCharts = new Set()
            if (this._animatedCharts.has(chartKey)) {
                if (!config.options) config.options = {}
                config.options.animation = false
            } else {
                this._animatedCharts.add(chartKey)
            }
        } catch (e) {
            if (DEBUG_MODE) console.warn('Chart animation gating failed:', e)
        }

        // Create Chart.js instance
        let chartInstance = null
        try {
            chartInstance = new Chart(canvas, config)
        } catch (error) {
            console.error('Failed to create Chart.js instance:', error)
            // Fallback to canvas text
            const ctx = canvas.getContext('2d')
            ctx.fillStyle = '#cc6666'
            ctx.font = '14px system-ui, Arial'
            ctx.fillText('Chart Error: ' + error.message, 10, 30)
            this.applyNodeStyles(container, node)
            return container
        }
        
        // Handle resize
        // The axes, grid and legend in the theme's colours rather than ones that only read on a
        // dark page. The theme reaches the chart as CSS variables, which a canvas cannot read and
        // which are only there once the chart is in the page - so on its first measuring.
        let themed = false
        const takeTheTheme = () => {
            if (themed || !chartInstance || !container.isConnected) return
            themed = true
            const style = getComputedStyle(container)
            const text = style.getPropertyValue('--ov-muted').trim() || style.color
            const line = style.getPropertyValue('--ov-line').trim()
            const options = chartInstance.options
            if (text) {
                options.plugins.legend.labels.color = text
                options.scales.x.ticks.color = text
                options.scales.y.ticks.color = text
            }
            if (line) {
                options.scales.x.grid.color = line
                options.scales.y.grid.color = line
            }
            chartInstance.update('none')
        }

        const resizeObserver = new ResizeObserver(() => {
            takeTheTheme()
            computeSize()
            if (chartInstance) {
                chartInstance.resize()
            }
        })
        resizeObserver.observe(container)
        
        // Store chart instance for cleanup
        container._chartInstance = chartInstance
        container._resizeObserver = resizeObserver
        
        this.applyNodeStyles(container, node)
        return container
    }
}

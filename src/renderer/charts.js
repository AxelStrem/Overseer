import { DEBUG_MODE, textWithoutIcons } from './shared.js'
import { partOnDemand } from './parts.js'

const chartLibrary = partOnDemand(() => import('./chart_library.js'))
/// Fetches what draws a chart, for whoever has to have it before drawing one.
export const loadCharts = () => chartLibrary.load()

const DEFAULT_COLOR = '#4A90E2'
const OVER_COLOR = '#e63e11'

// A figure a bar can be a share of.
const limited = ({ limit }) => isFinite(limit) && limit > 0
// A figure as a bar's tooltip says it: whole from a hundred up, to a tenth below.
const roundFigure = (n) => (Math.abs(n) >= 100 ? Math.round(n) : Math.round(n * 10) / 10)
// The x axis of a bar chart, which only names the bars.
const quietAxis = () => ({ grid: { display: false }, ticks: { font: { size: 10 } } })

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

// A size in pixels: a number, with `px` or no unit. Any other - a share, `em`, `calc()` - is the
// page's to work out.
const isPixelSize = (v) => /^-?\d+(\.\d+)?(px)?$/.test(String(v ?? '').trim())
const isPercent = (v) => String(v ?? '').trim().endsWith('%')
const isParts = (v) => /^\d+(\.\d+)?fr$/.test(String(v ?? '').trim())

// How a line goes from one point to the next: `straight`, `smooth` or `step`. Smooth is
// monotone, so a curve never bulges past the points it joins - a week of the same figure stays
// flat.
const curveOptions = (curve) => {
    switch ((curve || 'straight').toString().toLowerCase()) {
        case 'smooth': return { tension: 0.4, cubicInterpolationMode: 'monotone', stepped: false }
        case 'step': return { tension: 0, stepped: true }
        default: return { tension: 0, stepped: false }
    }
}

// A click on a plot's legend entry steps it through these: all drawn, its curve without the
// points, and nothing.
const LEGEND_STATES = ['all', 'curve', 'hidden']
const POINT_SIZE = { pointRadius: 3, pointHoverRadius: 5 }

// Whether the plot whose dots are `datasets[index]` draws a line the points can be taken from.
// A plot with a single point, or one that draws no line, has only its points.
const drawsCurve = (datasets, index) =>
    datasets.some(d => d.trendOf === index) ||
    (datasets[index].showLine !== false && datasets[index].data.length > 1)

// Puts a plot in `state`: its dots and its fitted line are shown or not, and the dots are drawn
// at their size or not at all. `visibility` is how the shown part is set: on a built chart it
// goes through Chart.js, on a config it is the dataset's own `hidden`.
const applyLegendState = (datasets, index, state, visibility) => {
    const dots = datasets[index]
    dots.legendState = state
    Object.assign(dots, state === 'curve' ? { pointRadius: 0, pointHoverRadius: 0 } : POINT_SIZE)
    datasets.forEach((dataset, i) => {
        if (i === index || dataset.trendOf === index) visibility(i, state !== 'hidden')
    })
}

// Where `value` stands in `from`, which is in order, said in the terms of `to`: in proportion
// between two neighbours, and past either end at the end's own pace.
const between = (from, to, value) => {
    const n = from.length
    if (n === 0) return value
    if (n === 1) return to[0]
    let i = 1
    while (i < n - 1 && from[i] < value) i++
    const span = from[i] - from[i - 1]
    if (span === 0) return to[i - 1]
    return to[i - 1] + (value - from[i - 1]) / span * (to[i] - to[i - 1])
}

// Words in place of a chart that cannot be drawn, a line each.
const sayOnCanvas = (canvas, color, lines) => {
    const ctx = canvas.getContext('2d')
    if (!ctx) return
    ctx.fillStyle = color
    ctx.font = '14px system-ui, Arial'
    lines.forEach((line, i) => ctx.fillText(line, 10, 30 + 20 * i))
}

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
        const { container, canvas, ratio } = this.chartBox(node)
        // Chart.js sizes the canvas from its box, or as half its width, unless told the ratio.
        const shaped = (config) => {
            if (config && ratio) Object.assign(config.options, { maintainAspectRatio: true, aspectRatio: ratio })
            return config
        }
        const plots = (node.children || []).filter(c => (c.node_type || '').toLowerCase() === 'plot')

        // A pie is a different shape of question: not a series over an axis, but a handful of
        // parts of one whole. Each plot contributes a single `amount` and its own colour, and
        // the axes and domains of a line chart have nothing to say about it.
        const kind = (this.getParameterValue(node, 'kind') || 'line').toString().toLowerCase()
        if (kind === 'pie' || kind === 'doughnut') {
            return this.placeChart(container, canvas, shaped(this.pieChartConfig(kind, plots)))
        }
        if (kind === 'bar') {
            return this.placeChart(container, canvas, shaped(this.barChartConfig(plots)))
        }

        const config = shaped(this.lineChartConfig(node, plots))
        if (!config) {
            // Show placeholder when no data is available
            sayOnCanvas(canvas, '#666', ['Chart: ' + (node.name || 'Unnamed'),
                '(no series yet — add plot nodes with source/x/y)'])
            this.applyNodeStyles(container, node)
            return container
        }
        return this.drawChart(node, container, canvas, config)
    }

    // The chart's box and its canvas, sized by the chart's width, height and aspect ratio.
    // `ratio` is the aspect ratio when it decides the height: null without one, or when the chart
    // states a height. Once drawn, Chart.js sizes the canvas with the box.
    chartBox(node) {
        const container = document.createElement('div')
        container.className = 'overseer-chart'
        // Placed above the chart, as any popup is where there is room, so it stays clear of the
        // chart's own tooltips for its points.
        this.sayOnHover(container, node, textWithoutIcons(this.getParameterValue(node, 'label') || ''),
            { fromContext: false })

        const canvas = document.createElement('canvas')
        container.appendChild(canvas)

        // Through the css converter: `260px` reaches here as { Pixels: 260 }, which the size
        // parser below turns into "[object Object]" and quietly discards in favour of the
        // container's width. Percentages happen to arrive as strings, which is why charts sized
        // that way have always worked and ones sized in pixels never did.
        const asCss = (v) => (v === null || v === undefined ? v : this.convertCssSizeValue(v))
        const rawW = asCss(this.getParameterValue(node, 'width'))
        const rawH = asCss(this.getParameterValue(node, 'height'))
        const aspect = parseAspectRatio(this.getParameterValue(node, 'aspect-ratio')) // width/height

        // The box is not in the page yet, so a share of its width is taken of the window's, any
        // other width the page works out starts as the window's, and a share of its height is not
        // known: it starts at the height of a chart that states none.
        const most = Math.max(10, document.documentElement.clientWidth || 0, window.innerWidth || 0)
        const asked = isPixelSize(rawW) || isPercent(rawW) ? parseDim(rawW, most, most) : most
        const defaultH = aspect ? Math.max(10, Math.round(asked / aspect)) : Math.max(200, Math.round(asked * 0.5))
        const width = Math.max(50, Math.min(asked, most))
        const height = Math.max(50, isPixelSize(rawH) ? parseDim(rawH, 0, defaultH) : defaultH)

        canvas.style.width = width + 'px'
        canvas.style.height = height + 'px'

        // Said to the page as well: the stylesheet leaves a canvas's height to its shape, which
        // for an empty one, waiting for what draws it, would be 2:1.
        const ratio = rawH === null || rawH === undefined ? aspect : null
        if (ratio) canvas.style.aspectRatio = String(ratio)

        // A height in percent is a share of what the chart stands in - beside a list, the list's
        // height - and one in parts a share of what its column has left. The box takes the height
        // and the canvas follows the box, lying over it, so the drawing never holds the box open:
        // a canvas in the flow would keep the row as tall as it once was after the list beside it
        // got shorter. In a row, whose height comes only from its tallest member, a percentage
        // never resolves, so there the stylesheet stretches the chart to the row instead.
        const fills = isPercent(rawH) || isParts(rawH)
        if (fills) container.classList.add('fills')

        // The box takes its size as any node does, whatever the kind of chart, and the canvas
        // follows it. A percentage is written from the value read above, which has a formula's
        // worked out.
        this.applySizes(container, node)
        if (isPercent(rawW)) container.style.width = rawW
        // The stylesheet gives one that states no width a share of its row, where it would fold.
        container.classList.toggle('states-no-width', rawW === null || rawW === undefined || rawW === '')

        // A chart given a width in pixels, or a height of its own, keeps it. The stylesheet
        // stretches a canvas to its container, which is right for a chart that owns a row and
        // wrong for one placed beside other things: in a horizontal group the container has no
        // width of its own, so it collapses and takes the chart with it - a bordered box with
        // nothing in it.
        const statesHeight = rawH !== null && rawH !== undefined && !fills
            && !['auto', 'fit-content'].includes(String(rawH).trim())
        if (isPixelSize(rawW) || statesHeight) container.classList.add('sized')
        if (isPixelSize(rawW)) {
            container.style.flex = '0 0 auto'
            container.style.width = width + 'px'
        }
        if (isPixelSize(rawH)) container.style.height = height + 'px'

        return { container, canvas, ratio }
    }

    // A pie or a bar chart, drawn as it is: unlike a line chart it has no first-time animation
    // gate, theme colours, background or node styles. No config, nothing drawn.
    placeChart(container, canvas, config) {
        if (!config) return container
        this.whenChartsCanBeDrawn(container, canvas, (Chart) => {
            const chart = new Chart(canvas, config)
            canvas._chartInstance = chart
            container._chartInstance = chart
        })
        return container
    }

    // Calls `draw` with Chart.js: at once when it is here, or when it has come. The empty canvas
    // keeps the chart's place meanwhile, taking the size the chart will. Until then the box holds
    // a stand-in for its chart, so that cleaning the box up, which destroys the chart in it, gives
    // up a drawing still to come.
    whenChartsCanBeDrawn(container, canvas, draw) {
        if (chartLibrary.now) {
            draw(chartLibrary.now.Chart)
            return
        }
        let wanted = true
        container._chartInstance = { destroy() { wanted = false } }
        chartLibrary.load().then(({ Chart }) => {
            if (!wanted) return
            container._chartInstance = null
            // Chart.js takes its size from the page if the canvas stands in it, and otherwise from
            // the canvas until it does. A chart drawn at once is made before its box is in the
            // page, so this one is made off it too, to come out the same.
            document.createElement('div').appendChild(canvas)
            try { draw(Chart) } finally { container.appendChild(canvas) }
        }, (error) => {
            console.error('Failed to load Chart.js:', error)
            if (!wanted) return
            // As many pixels as it is shown at, or the words would be stretched with it.
            // Both read before either is set, since the one follows the other.
            const { clientWidth, clientHeight } = canvas
            if (clientWidth && clientHeight) Object.assign(canvas, { width: clientWidth, height: clientHeight })
            sayOnCanvas(canvas, '#cc6666', ['The chart could not be loaded.', 'Reload the page to see it.'])
        }).catch((error) => console.error('Failed to draw a chart:', error))
    }

    pieChartConfig(kind, plots) {
        const labels = []
        const values = []
        const colors = []
        for (const { amount, label, color } of this.chartFigures(plots)) {
            if (!isFinite(amount) || amount <= 0) continue
            labels.push(label || 'Slice')
            values.push(amount)
            colors.push(this.convertColorValue(color || DEFAULT_COLOR))
        }
        if (values.length === 0) return null

        return {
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
        }
    }

    // A bar chart where no plot gives a limit is a distribution - days in each weight bracket -
    // and its figures share one unit, so they are drawn as they are, on an axis in that unit,
    // with no line and nothing over. A chart where any plot gives a limit is a chart of shares.
    barChartConfig(plots) {
        const figures = this.chartFigures(plots)
        return figures.some(limited) ? this.limitBarConfig(figures) : this.distributionBarConfig(figures)
    }

    distributionBarConfig(figures) {
        const shown = figures.filter(({ amount }) => isFinite(amount))
        if (shown.length === 0) return null
        // A plot's figures share its suffix; the axis takes the first, as a chart that mixes
        // units on one axis has no single right one.
        const suffix = shown[0].suffix
        return {
            type: 'bar',
            data: {
                labels: shown.map(({ label }) => label || 'Bar'),
                datasets: [{
                    data: shown.map(({ amount }) => amount),
                    backgroundColor: shown.map(({ color }) => this.convertColorValue(color || DEFAULT_COLOR)),
                    borderWidth: 0,
                }],
            },
            options: {
                responsive: true,
                maintainAspectRatio: false,
                scales: {
                    x: quietAxis(),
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
                                return fact ? `${item.label}: ${roundFigure(fact.amount)}${fact.suffix}` : item.label
                            },
                        },
                    },
                },
            },
        }
    }

    // A bar chart against a limit. Not a series and not parts of a whole: a handful of figures
    // that are each supposed to stay under a number of their own.
    //
    // The bars are normalised, so what is drawn is the *share of the limit used* rather than the
    // figure itself. That is the whole point of it: salt in grams and caffeine in milligrams
    // differ by a factor of a thousand, and on a shared axis the salt bar is invisible and the
    // chart says nothing. Against their own limits they are comparable, and the limit line is
    // the one thing worth reading - a bar over it is over it, whatever the units were.
    //
    // The real figures are kept for the tooltip, because "84% of the salt you are allowed" is
    // the reading and "4.2 g of 5 g" is the fact behind it.
    limitBarConfig(figures) {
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
                ? this.convertColorValue(OVER_COLOR)
                : this.convertColorValue(color || DEFAULT_COLOR))
            facts.push({ amount, limit, suffix })
        }
        if (shares.length === 0) return null

        // How tall to make the axis, which is the one real design decision here.
        //
        // Not simply the tallest bar: on real days the sugar figure reaches four times its
        // limit, and an axis that fits it leaves the other four bars a few pixels high and the
        // limit line down in the noise. Not a fixed ceiling either, or a day when everything
        // came in under would draw five stubs against a line near the top.
        //
        // So: always leave room above the line, always keep the line in the upper half, and stop
        // growing at three times over. A bar past that is clipped, stays red, and says the real
        // figure when pointed at - by then "a lot" is the whole reading anyway.
        const tallest = Math.max(1.5, Math.min(3, Math.max(...shares) * 1.1))

        return {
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
                        // annotation because the annotation plugin is not loaded, and one flat
                        // dataset says the same thing with nothing new to register.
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
                    x: quietAxis(),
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
                                return `${item.label}: ${roundFigure(fact.amount)}${fact.suffix} of `
                                    + `${roundFigure(fact.limit)}${fact.suffix} (${share}%)`
                            },
                        },
                    },
                },
            },
        }
    }

    // What each plot of a line chart has to draw, read once: the x axis is laid out from all of
    // them. A plot with no points, or points that do not parse, draws nothing.
    chartPlotted(plots) {
        const plotted = []
        for (const plot of plots) {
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
        return plotted
    }

    // `x-scale="even"` gives every x the chart has, across its plots, one equal step, so months
    // without a point take no more room than a day between two. The axis Chart.js draws is then
    // one of ranks, and everything that reads it - ticks, tooltips, the domain - goes through
    // `toAxis` and `fromAxis` to get from a real x to its place and back.
    chartXAxis(node, plotted) {
        const evenX = (this.getParameterValue(node, 'x-scale') || '').toString().toLowerCase() === 'even'
        const xsInOrder = evenX
            ? [...new Set(plotted.flatMap(p => p.points.map(q => q.x)).filter(Number.isFinite))].sort((a, b) => a - b)
            : []
        const ranks = xsInOrder.map((_, i) => i)
        return {
            evenX,
            toAxis: (x) => evenX ? between(xsInOrder, ranks, x) : x,
            fromAxis: (at) => evenX ? between(ranks, xsInOrder, at) : at,
        }
    }

    // A line fitted to the points rather than drawn through them: at each place along the plot,
    // a straight line fitted to the nearest `share` of its points, the nearer weighing more
    // (LOESS). One odd day moves it a little; a run of them moves it all the way.
    chartTrend(points, share) {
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
            let low = Infinity, high = -Infinity
            for (const p of sorted) {
                const d = reach > 0 ? Math.abs(p.x - x0) / reach : 0
                if (d >= 1) continue
                const w = (1 - d ** 3) ** 3
                const dx = p.x - x0
                sw += w; swx += w * dx; swy += w * p.y; swxx += w * dx * dx; swxy += w * dx * p.y
                if (w > 0) { low = Math.min(low, p.y); high = Math.max(high, p.y) }
            }
            if (sw === 0) continue
            const spread = sw * swxx - swx * swx
            // Points all at one x have no slope to fit: their weighted mean is the answer.
            const fitted = spread > 1e-9 * sw * swxx
                ? (swy * swxx - swx * swxy) / spread
                : swy / sw
            // Inside a gap the nearest points all lie on one side of it, and their line would run
            // on along their slope far past them; the line is kept within the points it was fitted to.
            const y = Math.min(high, Math.max(low, fitted))
            line.push({ x: x0, y })
        }
        return line
    }

    // The bounds of a line chart's axes: the ones it states, else the ones the resolver worked
    // out from its plots, with x put on the axis as it is drawn. A bound not known is NaN.
    chartDomain(node, toAxis, evenX) {
        // A date or a time stands on a time axis as its milliseconds, as the points' x do; read
        // as a number it would be its year.
        const asNumber = (v) => typeof v === 'string' && /^\d{4}-\d{2}-\d{2}/.test(v.trim()) ? Date.parse(v) : parseFloat(v)
        const bound = (name) => {
            const said = asNumber(this.getParameterValue(node, 'domain-' + name))
            return isNaN(said) ? parseFloat(this.getParameterValue(node, '_computed_' + name.replace(/-/g, '_'))) : said
        }
        let xmin = bound('x-min')
        let xmax = bound('x-max')
        const ymin = bound('y-min')
        const ymax = bound('y-max')
        if (evenX) {
            if (!isNaN(xmin)) xmin = toAxis(xmin)
            if (!isNaN(xmax)) xmax = toAxis(xmax)
        }
        return { xmin, xmax, ymin, ymax }
    }

    // What a chart is known by from one render to the next.
    chartKey(node) {
        return Array.isArray(node.__overseer_path)
            ? node.__overseer_path.join('/')
            : (node.name || node.node_type || 'chart')
    }

    // A line chart of its plots' series, or null when no plot has a point yet.
    lineChartConfig(node, plots) {
        const plotted = this.chartPlotted(plots)
        if (plotted.length === 0) return null
        const { evenX, toAxis, fromAxis } = this.chartXAxis(node, plotted)

        // A curve is said by the chart for all its plots or by a plot for itself. `trend` is the
        // one that joins nothing: the points are dots, and a line is fitted to them.
        const chartCurve = this.getParameterValue(node, 'curve')
        const chartSmoothing = this.getParameterValue(node, 'smoothing')
        const hover = (this.getParameterValue(node, 'hover') ?? '').toString().toLowerCase()

        if (!this._legendStates) this._legendStates = new Map()
        const chartKey = this.chartKey(node)
        const datasets = []
        const allDataPoints = []
        for (const [place, { plot, points }] of plotted.entries()) {
            // On an even axis a point stands at its rank and keeps its real x in `at`, for the
            // tooltip.
            const data = evenX
                ? points.map(p => ({ x: toAxis(p.x), y: p.y, at: p.x }))
                : points
            allDataPoints.push(...points)

            const color = this.convertColorValue(this.getParameterValue(plot, 'color') || DEFAULT_COLOR)
            // A canvas holds only text, so a label's icons are left out of the legend.
            const label = textWithoutIcons(this.getParameterValue(plot, 'label') || '') || plot.name || 'Series'
            const curve = (this.getParameterValue(plot, 'curve') ?? chartCurve ?? '').toString().toLowerCase()

            // A trend is fitted where the points are drawn, so on an even axis to their ranks.
            // Under three points there is nothing to be the trend of, and the plot is straight.
            let trend = []
            if (curve === 'trend') {
                const said = parseFloat(this.getParameterValue(plot, 'smoothing') ?? chartSmoothing)
                trend = this.chartTrend(data, isNaN(said) ? 0.5 : Math.min(1, Math.max(0, said)))
            }

            const index = datasets.length
            datasets.push({
                label: label,
                data: data,
                borderColor: color,
                backgroundColor: color + '20', // Add transparency for fill
                borderWidth: 2,
                fill: false,
                ...curveOptions(curve),
                ...(trend.length ? { showLine: false } : {}),
                legendKey: chartKey + '|' + (plot.name || place),
                ...POINT_SIZE
            })
            if (trend.length) {
                // The fitted line is a dataset of its own, since Chart.js draws one line per
                // dataset; `trendOf` names the dots it belongs to, so that the legend and the
                // tooltips below take the two as the one plot they are.
                datasets.push({
                    label: label,
                    data: trend,
                    trendOf: index,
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
            // A plot comes back as it was left in the legend, since an edit anywhere in the
            // document builds the chart anew.
            const saved = this._legendStates.get(datasets[index].legendKey)
            if (saved && saved !== 'all' && (saved !== 'curve' || drawsCurve(datasets, index))) {
                applyLegendState(datasets, index, saved, (i, shown) => { datasets[i].hidden = !shown })
            }
        }

        // Determine if X axis looks like time data
        const xValues = allDataPoints.map(p => p.x)
        const xLooksLikeTime = xValues.length > 0 && xValues.every(x => Math.abs(x) > 1e10)

        // A point's x as a tooltip says it.
        const sayX = (item) => {
            const x = item.raw && item.raw.at !== undefined ? item.raw.at : item.parsed.x
            if (xLooksLikeTime) return new Date(x).toLocaleString()
            return evenX ? String(x) : (item.label || String(x))
        }

        const config = {
            type: 'line',
            data: {
                datasets: datasets
            },
            options: {
                responsive: true,
                maintainAspectRatio: false,
                // `hover="point"` finds the one point nearest the cursor, else a slice of the
                // plots under it.
                interaction: hover === 'point'
                    ? { mode: 'nearest', axis: 'xy', intersect: false }
                    : { mode: 'slice', intersect: false },
                plugins: {
                    legend: {
                        display: true,
                        position: 'top',
                        labels: {
                            usePointStyle: true,
                            padding: 20,
                            color: '#cccccc',
                            // A plot drawn as a trend is listed once, by its dots.
                            filter: (item, data) => data.datasets[item.datasetIndex].trendOf === undefined,
                            // A plot shown by its curve alone is listed with a stroke where its
                            // dot was.
                            generateLabels: (chart) => chartLibrary.now.Chart.defaults.plugins.legend.labels.generateLabels(chart)
                                .map(item => chart.data.datasets[item.datasetIndex].legendState === 'curve'
                                    ? { ...item, pointStyle: 'line' }
                                    : item)
                        },
                        // A click steps the plot through all of it, its curve without the points
                        // and none of it, taking its fitted line with it.
                        onClick: (_event, item, legend) => {
                            const chart = legend.chart
                            const datasets = chart.data.datasets
                            const index = item.datasetIndex
                            const states = drawsCurve(datasets, index) ? LEGEND_STATES : ['all', 'hidden']
                            const now = chart.isDatasetVisible(index) ? datasets[index].legendState || 'all' : 'hidden'
                            const next = states[(states.indexOf(now) + 1) % states.length]
                            applyLegendState(datasets, index, next, (i, shown) => chart.setDatasetVisibility(i, shown))
                            this._legendStates.set(datasets[index].legendKey, next)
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
                        // The plots of a slice each have their points at their own xs, so the
                        // title says the x only when the points share it, and each line says
                        // its own when they do not.
                        callbacks: {
                            title: function(tooltipItems) {
                                const xs = new Set(tooltipItems.map(sayX))
                                return xs.size === 1 ? [...xs][0] : ''
                            },
                            label: function(item) {
                                const said = `${item.dataset.label}: ${item.formattedValue}`
                                const all = this.dataPoints || [item]
                                return new Set(all.map(sayX)).size > 1 ? `${said} (${sayX(item)})` : said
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

        // An axis takes its bounds only when both ends are known. Ends that meet - one point, or
        // points that all share an x or a y - are moved apart, since Chart.js widens such a range
        // only when it found the ends itself, and given them it draws an axis of no width.
        let { xmin, xmax, ymin, ymax } = this.chartDomain(node, toAxis, evenX)
        if (!isNaN(xmin) && !isNaN(xmax)) {
            const pad = evenX ? 1 : xLooksLikeTime ? 86400000 : Math.max(1, Math.abs(xmin) * 0.05)
            ;[xmin, xmax] = this.chartApart(node, 'x', xmin, xmax, pad)
            config.options.scales.x.min = xmin
            config.options.scales.x.max = xmax
        }
        if (!isNaN(ymin) && !isNaN(ymax)) {
            ;[ymin, ymax] = this.chartApart(node, 'y', ymin, ymax, Math.max(1, Math.abs(ymin) * 0.05))
            config.options.scales.y.min = ymin
            config.options.scales.y.max = ymax
        }
        return config
    }

    // The two ends of an axis, moved `pad` apart from where they meet. An end the chart states
    // with `domain-*` stays where it is, unless both are stated.
    chartApart(node, axis, min, max, pad) {
        if (min !== max) return [min, max]
        const stated = (end) => !isNaN(parseFloat(this.getParameterValue(node, `domain-${axis}-${end}`)))
        const keepMin = stated('min') && !stated('max')
        const keepMax = stated('max') && !stated('min')
        if (keepMin) return [min, max + pad]
        if (keepMax) return [min - pad, max]
        return [min - pad, max + pad]
    }

    // A line chart into its box: its background, the first-time animation, the theme's colours
    // taken once it is in the page.
    drawChart(node, container, canvas, config) {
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
            const chartKey = this.chartKey(node)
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

        let chartInstance = null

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

        // Tells when the chart is in the page. The size is Chart.js's own to follow: changed in this
        // callback it would change the box being watched, which the browser reports as an error.
        // Kept on the box for its cleanup, as the chart is.
        const watchForThePage = () => {
            const observer = new ResizeObserver(() => {
                takeTheTheme()
                if (themed) observer.disconnect()
            })
            observer.observe(container)
            container._resizeObserver = observer
        }

        this.whenChartsCanBeDrawn(container, canvas, (Chart) => {
            try {
                chartInstance = new Chart(canvas, config)
            } catch (error) {
                console.error('Failed to create Chart.js instance:', error)
                sayOnCanvas(canvas, '#cc6666', ['Chart Error: ' + error.message])
                return
            }
            container._chartInstance = chartInstance
            watchForThePage()
        })

        this.applyNodeStyles(container, node)
        return container
    }
}

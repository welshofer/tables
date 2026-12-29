(function (host, scriptArgs) {
    "use strict";
    delete globalThis.__tablesCall;
    function plotRanges(args) {
        if (!args || typeof args !== "object" || Array.isArray(args)) return;
        for (const [key, automatic] of [["x_range", false], ["y_range", true]]) {
            const range = args[key];
            if (range === undefined) continue;
            if (!Array.isArray(range) || range.length !== 2
                || ![range[0], range[1]].every(v => Number.isFinite(v) || automatic && v === null))
                throw new Error("Give two finite limits for each axis; null keeps a y end automatic.");
        }
    }
    function tool(name, args = {}) {
        name = String(name);
        if (name.includes("\0")) throw new Error("A tool’s name can’t contain a null character.");
        if (!args || typeof args !== "object" || Array.isArray(args))
            throw new Error("The tool’s arguments must be a JSON object.");
        if (name === "create_plot") plotRanges(args);
        if (name === "edit" && Array.isArray(args.calls))
            for (const call of args.calls)
                if (call && call.tool === "create_plot") plotRanges(call.arguments);
        const json = JSON.stringify(args);
        if (json === undefined) throw new Error("The tool’s arguments must be a JSON object.");
        return JSON.parse(host(name, json));
    }
    function print(...values) {
        const text = values.map(v => v !== null && typeof v === "object" ? JSON.stringify(v) : String(v)).join(" ");
        tool("print", {text: text + "\n"});
    }
    const same = (a, b) => a.trim().toLowerCase() === String(b).trim().toLowerCase();
    const letter = col => {
        let text = "";
        do { text = String.fromCharCode(65 + col % 26) + text; col = Math.floor(col / 26) - 1; } while (col >= 0);
        return text;
    };
    function bounds(address) {
        const m = String(address).trim().toUpperCase().match(/^\$?([A-Z]{1,3})\$?([1-9]\d*)(?::\$?([A-Z]{1,3})\$?([1-9]\d*))?$/);
        if (!m) throw new Error(`“${address}” isn’t a range. Use one like A1:D20.`);
        const col = s => [...s].reduce((n, c) => n * 26 + c.charCodeAt(0) - 64, 0) - 1;
        const [a, b, c, d] = [col(m[1]), Number(m[2]), col(m[3] || m[1]), Number(m[4] || m[2])];
        return {start: letter(Math.min(a, c)) + Math.min(b, d), col: Math.min(a, c), row: Math.min(b, d), cols: Math.abs(c - a) + 1, rows: Math.abs(d - b) + 1};
    }
    function read(table, range, how = "plain") {
        // At once, so that nobody can change the table between two parts of it.
        const args = {table, all: true};
        if (how) args[how] = true;
        if (range !== undefined) args.range = range;
        return tool("read_table", args);
    }
    function headings(data) {
        const names = data.headings || Array(bounds(data.size).cols).fill("");
        let keys = names.map((name, i) => name && names.indexOf(name) === names.lastIndexOf(name) ? name : letter(i));
        while (new Set(keys).size < keys.length) {
            const old = keys;
            keys = old.map((key, i) => old.indexOf(key) === old.lastIndexOf(key) ? key : letter(i));
        }
        return keys;
    }
    function cells(rows) {
        if (!Array.isArray(rows) || !rows.every(row => Array.isArray(row) && row.every(v =>
            v === null || typeof v === "string" || typeof v === "boolean" || typeof v === "number" && Number.isFinite(v))))
            throw new Error("Give rows of cells: text, numbers, true, false or null.");
        return rows;
    }
    function fixed() {
        throw new Error("Set value or input. The text is what shows.");
    }
    class Cells {
        constructor(table, address, single) {
            this.table = table;
            this.address = String(address).trim();
            this.bounds = bounds(address);
            if (single && (this.bounds.cols !== 1 || this.bounds.rows !== 1))
                throw new Error(`“${address}” isn’t a cell. Use one like B2.`);
        }
        get values() { return read(this.table, this.address).rows; }
        set values(rows) { this.write(rows, false); }
        write(rows, exact) {
            cells(rows);
            if (rows.length > this.bounds.rows || rows.some(row => row.length > this.bounds.cols))
                throw new Error("The cells don’t fit in this range.");
            let current = [];
            try { current = exact ? this.inputs : this.values; }
            // A write can grow the table beyond the cells that can be read.
            catch (error) { if (!error.message.includes("only has the cells ")) throw error; }
            const same = (v, r, c) => v === current[r]?.[c];
            if (rows.every((row, r) => row.every((v, c) => same(v, r, c)))) return;
            // An empty cell is sent as well, or a formula of the rows above could go on into it. As a
            // value, "" can be what a formula came to.
            rows = rows.map((row, r) => row.map((v, c) =>
                v === null || exact && v === "" ? "" : same(v, r, c) ? null : v));
            tool("write_cells", {table: this.table, start: this.bounds.start, rows, exact});
        }
        get inputs() { return read(this.table, this.address, "exact").rows; }
        set inputs(rows) { this.write(rows, true); }
        get value() { return this.values[0]?.[0] ?? null; }
        set value(value) { this.values = [[value]]; }
        get text() { return read(this.table, this.address, "").rows[0]?.[0] ?? ""; }
        set text(text) { fixed(); }
        get input() { return this.inputs[0]?.[0] ?? ""; }
        set input(text) { this.inputs = [[text]]; }
        clear() {
            const rows = this.inputs.map(row => row.map(() => ""));
            this.inputs = rows;
            return this;
        }
        clearContent() { return this.clear(); }
        merge() { tool("merge_cells", {table: this.table, range: this.address}); return this; }
        unmerge() { tool("merge_cells", {table: this.table, range: this.address, unmerge: true}); return this; }
        breakApart() { return this.unmerge(); }
        getValues() { return this.values; }
        setValues(rows) { this.values = rows; return this; }
        getValue() { return this.value; }
        setValue(value) { this.value = value; return this; }
        getDisplayValues() { return read(this.table, this.address, "").rows; }
        getDisplayValue() { return this.text; }
        getInputs() { return this.inputs; }
        setInputs(rows) { this.inputs = rows; return this; }
    }
    class Table {
        constructor(data) {
            this.id = data.id;
            this.name = data.name;
            for (const key of ["size", "used", "pivot_of"])
                Object.defineProperty(this, key, {enumerable: true, get: () => this.current()[key]});
        }
        current() {
            const table = tool("list_canvases").canvases.flatMap(c => c.tables).find(t => t.id === this.id);
            if (!table) throw new Error(`There is no table named “${this.name}”. Choose one from canvas.tables.`);
            return table;
        }
        cell(address) { return new Cells(this.id, address, true); }
        range(address) { return new Cells(this.id, address, false); }
        get header() {
            const data = read(this.id, "A1");
            return data.header_row ? data.headings : [];
        }
        get columns() {
            const data = read(this.id, "A1");
            const size = bounds(data.size);
            return headings(data).map((name, i) => {
                const column = this.range(`${letter(i)}1:${letter(i)}${size.rows}`);
                column.name = name;
                return column;
            });
        }
        find(heading) {
            const data = read(this.id, "A1");
            const size = bounds(data.size);
            const matches = (data.headings || []).flatMap((name, i) =>
                name.trim() && same(name, heading) ? [i] : []);
            if (matches.length > 1)
                throw new Error(`Several columns are named “${heading}”. Use a column letter in range(), such as B1:B20.`);
            const col = matches[0] ?? Array.from({length: size.cols}, (_, i) => i)
                .find(i => same(letter(i), heading));
            if (col === undefined)
                throw new Error(`“${this.name}” has no column named “${heading}”. Choose ${headings(data).map(name => `“${name}”`).join(", ")}, or use a column letter.`);
            const found = this.range(`${letter(col)}1:${letter(col)}${size.rows}`);
            found.name = headings(data)[col];
            return found;
        }
        getRange(address) { return this.range(address); }
        getCell(address) { return this.cell(address); }
        get rows() {
            const data = read(this.id);
            const keys = headings(data);
            const count = bounds(data.size).rows;
            while (data.rows.length < count) data.rows.push([]);
            return data.rows.slice(data.header_row ? 1 : 0, data.footer_row ? -1 : undefined)
                .map(row => Object.fromEntries(keys.map((key, i) => [key, row[i] ?? null])));
        }
        // What its rows are grouped by, and the groups with their rows and summaries, or null.
        get categories() { return tool("read_table", {table: this.id, all: true}).categories ?? null; }
        add(rows) {
            if (!Array.isArray(rows)) {
                if (!rows || typeof rows !== "object") throw new Error("Give a row by its headings, or a list of rows.");
                const keys = headings(read(this.id, "A1"));
                for (const key of Object.keys(rows))
                    if (!keys.includes(key)) throw new Error(`“${this.name}” has no heading named “${key}”. Choose ${keys.map(k => `“${k}”`).join(", ")}.`);
                rows = [keys.map(key => {
                    if (!Object.hasOwn(rows, key)) return null;
                    const value = rows[key];
                    return value === null ? "" : value;
                })];
                if (rows[0].every(v => v === null)) rows[0].fill("");
                const added = tool("add_rows", {table: this.id, rows: cells(rows)});
                const area = bounds(added.range);
                if (area.cols < keys.length) {
                    added.range = `${area.start}:${letter(keys.length - 1)}${area.row}`;
                    const data = read(this.id, added.range, "");
                    if (data.hidden_columns) added.hidden_columns = data.hidden_columns;
                }
                return added;
            }
            return tool("add_rows", {table: this.id, rows: cells(rows).map(row => row.map(v => v ?? ""))});
        }
        addRows(rows) { return this.add(rows); }
    }
    class Canvas {
        constructor(data) {
            const {tables, charts, objects, ...about} = data;
            Object.assign(this, about);
            Object.defineProperties(this, {
                tables: {enumerable: true, get: () => this.current().tables.map(t => new Table(t))},
                charts: {enumerable: true, get: () => this.current().charts},
                objects: {enumerable: true, get: () => this.current().objects || []}
            });
        }
        current() {
            const data = tool("list_canvases").canvases.find(c => c.id === this.id);
            if (!data) throw new Error(`There is no canvas named “${this.name}”. Choose one from canvases.`);
            return data;
        }
        table(name) {
            const tables = this.current().tables;
            const table = tables.find(t => t.id === name) || tables.find(t => same(t.name, name));
            if (!table) throw new Error(`There is no table named “${name}”. Choose ${tables.map(t => `“${t.name}”`).join(", ")}, or use an id from canvas.tables.`);
            return new Table(table);
        }
        getTable(name) { return this.table(name); }
        getTables() { return this.tables; }
        addTable(name, rows = [], options = {}) {
            if (!options || typeof options !== "object" || Array.isArray(options)
                || Object.keys(options).some(key => !["header", "footer"].includes(key))
                || Object.values(options).some(value => typeof value !== "boolean"))
                throw new Error("Table options are header and footer. Set each to true or false.");
            return new Table(tool("create_table", {canvas: this.id, name, rows: cells(rows),
                header_row: options.header ?? true, footer_row: options.footer ?? false}));
        }
        addPlot(functions, options = {}) {
            if (!Array.isArray(functions) || functions.length < 1 || functions.length > 6
                || !functions.every(f => typeof f === "string"))
                throw new Error("Give one to six functions as text.");
            if (!options || typeof options !== "object" || Array.isArray(options)
                || Object.keys(options).some(key => !["xRange", "yRange", "title"].includes(key)))
                throw new Error("Plot options are xRange, yRange and title.");
            plotRanges({x_range: options.xRange, y_range: options.yRange});
            if (options.title !== undefined && typeof options.title !== "string")
                throw new Error("Give a title as text.");
            return tool("create_plot", {canvas: this.id, functions, x_range: options.xRange,
                y_range: options.yRange, title: options.title});
        }
    }
    function listing() { return tool("list_canvases").canvases.map(c => new Canvas(c)); }
    function canvasNamed(name) {
        const all = listing();
        const exact = all.find(c => c.id === name);
        if (exact) return exact;
        const matches = all.filter(c => same(c.name, name));
        if (matches.length > 1) throw new Error(`Several canvases are named “${name}”. Use an id from canvases.`);
        if (!matches.length) throw new Error(`There is no canvas named “${name}”. Choose ${all.map(c => `“${c.name}”`).join(", ")}, or use an id from canvases.`);
        return matches[0];
    }
    Object.assign(globalThis, {print, tool, canvasNamed, args: Object.freeze(scriptArgs)});
    Object.defineProperties(globalThis, {
        canvases: {get: listing},
        canvas: {get() {
            const open = listing().find(c => c.open);
            if (!open) throw new Error("There is no open canvas.");
            return open;
        }}
    });
})

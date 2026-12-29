//! The spreadsheet functions, and the names and signatures autocomplete shows.

use std::cmp::Ordering;
use std::collections::{BTreeMap, HashMap};

use super::calendar;
use super::date;
use super::engineering;
use super::eval::{Arg, Computed, Env, Grid, Res};
use super::maths;
use super::money;
use super::parse::Expr;
use super::pattern;
use super::refs::{MAX_COLS, MAX_ROWS, Pos, Rect};
use super::statistics;
use super::value::{ErrorKind, Format, Value, round_half_up};
use super::words;

pub struct Function {
    pub name: &'static str,
    pub args: &'static str,
    pub help: &'static str,
}

pub(crate) fn duration_name(name: &str) -> bool {
    matches!(
        name.trim_start_matches("_XLFN."),
        "DURATION"
            | "DUR2DAYS"
            | "DUR2HOURS"
            | "DUR2MILLISECONDS"
            | "DUR2MINUTES"
            | "DUR2SECONDS"
            | "DUR2WEEKS"
            | "STRIPDURATION"
    )
}

/// Check calls even when a foreign sheet reference is not engine syntax.
pub(crate) fn local_duration(input: &str) -> bool {
    let mut chars = input.chars().peekable();
    while let Some(c) = chars.next() {
        if matches!(c, '"' | '\'') {
            for end in chars.by_ref() {
                if end == c {
                    break;
                }
            }
        } else if c.is_ascii_alphabetic() || c == '_' {
            let mut name = c.to_ascii_uppercase().to_string();
            while let Some(c) =
                chars.next_if(|c| c.is_ascii_alphanumeric() || matches!(*c, '_' | '.'))
            {
                name.push(c.to_ascii_uppercase());
            }
            while chars.next_if(|c| c.is_whitespace()).is_some() {}
            if chars.peek() == Some(&'(') && duration_name(&name) {
                return true;
            }
        }
    }
    false
}

macro_rules! functions {
    ($($name:literal $args:literal $help:literal;)*) => {
        &[$(Function { name: $name, args: $args, help: $help }),*]
    };
}

/// The functions people reach for most, offered before the rest while typing a name.
pub const COMMON: [&str; 12] = [
    "SUM", "AVERAGE", "COUNT", "IF", "MAX", "MIN", "ROUND", "TODAY", "COUNTIF", "SUMIF", "VLOOKUP",
    "XLOOKUP",
];

/// Alphabetical, so prefix matches read in order.
pub const FUNCTIONS: &[Function] = functions! {
    "ABS" "number" "Size of a number without its sign";
    "ACOS" "number" "Angle in radians with this cosine";
    "ACOSH" "number" "Inverse hyperbolic cosine";
    "ACOT" "number" "Angle in radians with this cotangent. For example, recover an angle from a slope.";
    "ACOTH" "number" "Inverse hyperbolic cotangent. For example, reverse a hyperbolic ratio.";
    "ACSC" "number" "Angle in radians with this cosecant. For example, recover an angle from a reciprocal sine.";
    "ACSCH" "number" "Inverse hyperbolic cosecant. For example, reverse a hyperbolic reciprocal.";
    "ADDRESS" "row, column, [absolute], [a1], [table]" "Makes a cell address. ADDRESS(2, 2) gives “$B$2”.";
    "AGGREGATE" "function, options, range, [range_or_position], …" "A total that can leave out hidden rows, errors and other totals. For example, add visible sales.";
    "AND" "condition, …" "True when every condition is true";
    "ARABIC" "text" "Turns a Roman numeral into a number";
    "ASEC" "number" "Angle in radians with this secant. For example, recover an angle from a reciprocal cosine.";
    "ASECH" "number" "Inverse hyperbolic secant. For example, reverse a hyperbolic reciprocal.";
    "ASIN" "number" "Angle in radians with this sine";
    "ASINH" "number" "Inverse hyperbolic sine";
    "ATAN" "number" "Angle in radians with this tangent";
    "ATAN2" "x, y" "Angle in radians of a point seen from zero";
    "ATANH" "number" "Inverse hyperbolic tangent";
    "AVEDEV" "range, …" "Mean distance from the mean";
    "AVERAGE" "range, …" "Mean of the numbers";
    "AVERAGEIF" "range, criterion, [average_range]" "Mean of the cells that match";
    "AVERAGEIFS" "average_range, range, criterion, …" "Mean of the cells that match every criterion";
    "BASE" "number, radix, [places]" "Writes a number in another number system";
    "BETA.DIST" "number, alpha, beta, cumulative, [low], [high]" "Beta probability or density. For example, model a share between two limits.";
    "BETA.INV" "probability, alpha, beta, [low], [high]" "Beta value at a probability. For example, find a likely share.";
    "BETADIST" "number, alpha, beta, [low], [high]" "Cumulative beta probability. For example, model a share between two limits.";
    "BETAINV" "probability, alpha, beta, [low], [high]" "Beta value at a probability. For example, find a likely share.";
    "BIN2DEC" "number" "Turns a binary number into a decimal number";
    "BIN2HEX" "number, [places]" "Turns a binary number into hexadecimal";
    "BIN2OCT" "number, [places]" "Turns a binary number into octal";
    "BINOM.DIST" "successes, trials, probability, cumulative" "Binomial probability. For example, find the chance of two successes in four trials.";
    "BINOMDIST" "successes, trials, probability, cumulative" "Binomial probability. For example, find the chance of two successes in four trials.";
    "BITAND" "number1, number2" "Keeps the bits set in both numbers";
    "BITLSHIFT" "number, shift" "Moves a number’s bits to the left";
    "BITOR" "number1, number2" "Keeps the bits set in either number";
    "BITRSHIFT" "number, shift" "Moves a number’s bits to the right";
    "BITXOR" "number1, number2" "Keeps the bits set in just one number";
    "BYCOL" "array, lambda" "Calculates one value for each column";
    "BYROW" "array, lambda" "Calculates one value for each row";
    "CEILING" "number, [multiple]" "Rounds up to a multiple";
    "CEILING.MATH" "number, [multiple], [mode]" "Rounds up to a multiple, or negative numbers away from zero";
    "CHAR" "code" "The character with a number";
    "CHIDIST" "number, degrees" "Chance above a chi-square value. For example, compare an observed score with its expected spread.";
    "CHIINV" "probability, degrees" "Chi-square value for a right-tail chance. For example, find a cutoff for a test.";
    "CHISQ.DIST" "number, degrees, cumulative" "Chi-square probability or density. For example, measure the chance of a test score.";
    "CHISQ.DIST.RT" "number, degrees" "Chance above a chi-square value. For example, find a test’s right-tail probability.";
    "CHISQ.INV" "probability, degrees" "Chi-square value at a probability. For example, find a lower-tail cutoff.";
    "CHISQ.INV.RT" "probability, degrees" "Chi-square value for a right-tail chance. For example, find a test cutoff.";
    "CHISQ.TEST" "actual, expected" "Compares observed and expected counts. For example, test whether sales follow an expected mix.";
    "CHITEST" "actual, expected" "Compares observed and expected counts. For example, test whether counts follow an expected mix.";
    "CHOOSE" "index, value1, …" "Picks a value by position";
    "CHOOSECOLS" "range, column, …" "Picks columns by number, counting from either end";
    "CHOOSEROWS" "range, row, …" "Picks rows by number, counting from either end";
    "CLEAN" "text" "Removes characters that can’t be shown";
    "CODE" "text" "Number of the first character";
    "COLUMN" "[cell]" "Column number of a cell";
    "COLUMNS" "range" "Number of columns in a range";
    "COMBIN" "number, chosen" "Ways to choose some of a number of things";
    "COMBINA" "number, chosen" "Choices with repetition. For example, choose three scoops from five flavors.";
    "CONCAT" "text, …" "Joins text together";
    "CONCATENATE" "text, …" "Joins text together";
    "CONFIDENCE" "alpha, standard_deviation, size" "Half the width of a normal confidence interval";
    "CONFIDENCE.NORM" "alpha, standard_deviation, size" "Half the width of a normal confidence interval";
    "CONFIDENCE.T" "alpha, standard_deviation, size" "Half the width of a sample confidence interval";
    "CONVERT" "number, from_unit, to_unit" "Converts a number between units of the same kind";
    "CORREL" "y_range, x_range" "How closely two sets of numbers follow each other";
    "COS" "angle" "Cosine of an angle in radians";
    "COSH" "number" "Hyperbolic cosine";
    "COT" "angle" "Cotangent of an angle in radians. For example, find the reciprocal of a slope.";
    "COTH" "number" "Hyperbolic cotangent. For example, find a hyperbolic ratio.";
    "COUNT" "range, …" "How many cells hold numbers";
    "COUNTA" "range, …" "How many cells aren’t empty";
    "COUNTBLANK" "range" "How many cells are empty";
    "COUNTIF" "range, criterion" "How many cells match";
    "COUNTIFS" "range, criterion, …" "How many rows match every criterion";
    "COUNTUNIQUE" "range, …" "How many different values";
    "COVAR" "range1, range2" "How two sets of numbers vary together";
    "COVARIANCE.P" "range1, range2" "How two complete sets of numbers vary together";
    "COVARIANCE.S" "range1, range2" "How two samples vary together";
    "CSC" "angle" "Reciprocal sine of an angle in radians. For example, use a cosecant in a triangle.";
    "CSCH" "number" "Hyperbolic cosecant. For example, find a reciprocal hyperbolic sine.";
    "CUMIPMT" "rate, periods, present_value, first, last, [at_start]" "Interest paid over several periods";
    "CUMPRINC" "rate, periods, present_value, first, last, [at_start]" "What is paid back over several periods";
    "DATE" "year, month, day" "Makes a date";
    "DATEDIF" "start, end, unit" "Days (D), months (M) or years (Y) between dates";
    "DATEVALUE" "text" "Turns text into a date";
    "DAY" "date" "Day of the month";
    "DAYS" "end, start" "Days between two dates";
    "DB" "cost, salvage, life, period, [months]" "Loss of value at a fixed rate";
    "DDB" "cost, salvage, life, period, [factor]" "Loss of value at twice the even rate";
    "DEC2BIN" "number, [places]" "Writes a decimal number in binary";
    "DEC2HEX" "number, [places]" "Writes a decimal number in hexadecimal";
    "DEC2OCT" "number, [places]" "Writes a decimal number in octal";
    "DECIMAL" "text, radix" "Turns a number in another number system into decimal";
    "DEGREES" "angle" "Turns radians into degrees";
    "DEVSQ" "range, …" "Adds the squared distances from the mean";
    "DOLLAR" "number, [places]" "Writes a number as dollars";
    "DROP" "range, rows, [columns]" "Leaves out rows or columns from either end";
    "DUR2DAYS" "duration" "In Tables Canvas, duration as a number of days. For example, convert a time span for a calculation.";
    "DUR2HOURS" "duration" "In Tables Canvas, duration as a number of hours. For example, total hours on a timesheet.";
    "DUR2MILLISECONDS" "duration" "In Tables Canvas, duration as a number of milliseconds. For example, compare brief response times.";
    "DUR2MINUTES" "duration" "In Tables Canvas, duration as a number of minutes. For example, compare meeting lengths.";
    "DUR2SECONDS" "duration" "In Tables Canvas, duration as a number of seconds. For example, compare lap times.";
    "DUR2WEEKS" "duration" "In Tables Canvas, duration as a number of weeks. For example, compare project lengths.";
    "DURATION" "[weeks], [days], [hours], [minutes], [seconds], [milliseconds]" "In Tables Canvas, builds a time span without wrapping at midnight. For example, DURATION(0,1,2) is 26 hours. Not available in Classic.";
    "EDATE" "date, months" "The same day some months away";
    "EFFECT" "rate, periods_per_year" "Yearly rate with compound interest";
    "EOMONTH" "date, months" "Last day of a month";
    "EVEN" "number" "Rounds away from zero to an even number";
    "EXACT" "text1, text2" "True when texts match exactly";
    "EXP" "power" "e raised to a power";
    "EXPAND" "array, [rows], [columns], [pad]" "Pads an array to a larger rectangle";
    "EXPON.DIST" "number, rate, cumulative" "Exponential probability or density. For example, model a wait between arrivals.";
    "EXPONDIST" "number, rate, cumulative" "Exponential probability or density. For example, model a wait between arrivals.";
    "F.DIST" "number, degrees1, degrees2, cumulative" "F probability or density. For example, compare variation in two samples.";
    "F.DIST.RT" "number, degrees1, degrees2" "Chance above an F value. For example, find a variance test’s right-tail probability.";
    "F.INV" "probability, degrees1, degrees2" "F value at a probability. For example, find a lower-tail cutoff.";
    "F.INV.RT" "probability, degrees1, degrees2" "F value for a right-tail chance. For example, find a variance test cutoff.";
    "F.TEST" "sample1, sample2" "Compares two samples’ variation. For example, compare delivery times from two suppliers.";
    "FACT" "number" "Factorial of a number";
    "FACTDOUBLE" "number" "Multiplies every other whole number. For example, FACTDOUBLE(5) is 15.";
    "FDIST" "number, degrees1, degrees2" "Chance above an F value. For example, find a variance test’s right-tail probability.";
    "FILTER" "range, include, [if_empty]" "Keeps rows or columns that meet a condition";
    "FIND" "search, text, [start]" "Position of text, matching case";
    "FINV" "probability, degrees1, degrees2" "F value for a right-tail chance. For example, find a variance test cutoff.";
    "FIXED" "number, [places], [no_commas]" "Writes a number with this many decimals";
    "FLOOR" "number, [multiple]" "Rounds down to a multiple";
    "FLOOR.MATH" "number, [multiple], [mode]" "Rounds down to a multiple, or negative numbers toward zero";
    "FORECAST" "x, y_range, x_range" "Predicts a value along a straight line";
    "FORMULATEXT" "cell" "Shows the formula in a cell. FORMULATEXT(B2) shows what was typed in B2.";
    "FREQUENCY" "data, bins" "Counts numbers at each bin limit and above the last limit";
    "FTEST" "sample1, sample2" "Compares two samples’ variation. For example, compare two suppliers’ delivery times.";
    "FV" "rate, periods, payment, [present_value], [at_start]" "Future value of an investment";
    "GAMMA" "number" "Gamma function of a number";
    "GAMMA.DIST" "number, alpha, scale, cumulative" "Gamma probability or density. For example, model the wait for several arrivals.";
    "GAMMA.INV" "probability, alpha, scale" "Gamma value at a probability. For example, find a waiting-time cutoff.";
    "GAMMADIST" "number, alpha, scale, cumulative" "Gamma probability or density. For example, model the wait for several arrivals.";
    "GAMMAINV" "probability, alpha, scale" "Gamma value at a probability. For example, find a waiting-time cutoff.";
    "GAMMALN" "number" "Natural logarithm of the gamma function";
    "GCD" "number, …" "Largest number that divides them all";
    "GEOMEAN" "range, …" "Geometric mean";
    "GETPIVOTDATA" "value, pivot_cell, [field, item, …]" "Reads a pivot result by its group names";
    "HARMEAN" "range, …" "Harmonic mean";
    "HEX2BIN" "number, [places]" "Turns a hexadecimal number into binary";
    "HEX2DEC" "number" "Turns a hexadecimal number into decimal";
    "HEX2OCT" "number, [places]" "Turns a hexadecimal number into octal";
    "HLOOKUP" "value, range, row, [sorted]" "Finds a value in the first row";
    "HOUR" "time" "Hour of a time";
    "HSTACK" "range, …" "Joins ranges side by side";
    "HYPERLINK" "address, [text]" "Shows text that opens a web or mail address";
    "HYPGEOM.DIST" "successes, draws, population_successes, population, cumulative" "Probability of draws without replacement. For example, sample a shipment for defects.";
    "HYPGEOMDIST" "successes, draws, population_successes, population" "Probability of draws without replacement. For example, sample a shipment for defects.";
    "IF" "condition, if_true, [if_false]" "Chooses between two values";
    "IFERROR" "value, fallback" "Replaces an error";
    "IFNA" "value, fallback" "Replaces #N/A";
    "IFS" "condition, value, …" "The first value whose condition is true";
    "INDEX" "range, row, [column]" "The cell at a position, or a whole row or column with zero";
    "INDIRECT" "address, [a1]" "Reads one cell by its address. INDIRECT(“Revenue::B2”) reads B2 in Revenue; text does not follow renames or inserted rows.";
    "INT" "number" "Rounds down to a whole number";
    "INTERCEPT" "y_range, x_range" "Where the closest straight line crosses zero";
    "IPMT" "rate, period, periods, present_value, [future_value], [at_start]" "Interest in one payment";
    "IRR" "range, [guess]" "Rate of return of regular cash flows";
    "ISBLANK" "cell" "True for an empty cell";
    "ISERR" "value" "True for an error other than #N/A";
    "ISERROR" "value" "True for an error";
    "ISEVEN" "number" "True for an even number";
    "ISLOGICAL" "value" "True for TRUE and FALSE";
    "ISNA" "value" "True for #N/A";
    "ISNONTEXT" "value" "True for anything but text";
    "ISNUMBER" "value" "True for a number";
    "ISODD" "number" "True for an odd number";
    "ISOWEEKNUM" "date" "Week of the year, counted from Monday";
    "ISTEXT" "value" "True for text";
    "JOIN" "separator, text, …" "Joins text with a separator, empty cells too";
    "KURT" "range, …" "How heavy a sample’s tails are";
    "LAMBDA" "name, …, result" "Names a calculation to call with values";
    "LARGE" "range, n" "The nth largest number";
    "LCM" "number, …" "Smallest number they all divide";
    "LEFT" "text, [count]" "The first characters";
    "LEN" "text" "How many characters";
    "LET" "name, value, result_or_name, …" "Names values to use in the rest of the formula";
    "LN" "number" "Natural logarithm";
    "LOG" "number, [base]" "Logarithm, base 10 by default";
    "LOG10" "number" "Base 10 logarithm";
    "LOGINV" "probability, mean, deviation" "Lognormal value at a probability. For example, estimate a delivery-time cutoff.";
    "LOGNORM.DIST" "number, mean, deviation, cumulative" "Lognormal probability or density. For example, model positive delivery times.";
    "LOGNORM.INV" "probability, mean, deviation" "Lognormal value at a probability. For example, estimate a delivery-time cutoff.";
    "LOGNORMDIST" "number, mean, deviation" "Cumulative lognormal probability. For example, model positive delivery times.";
    "LOOKUP" "value, lookup_range, [result_range]" "Finds a value in sorted cells";
    "LOWER" "text" "Makes text lowercase";
    "MAKEARRAY" "rows, columns, lambda" "Calculates each cell from its row and column";
    "MAP" "array, …, lambda" "Calculates a value for each cell of matching arrays";
    "MATCH" "value, range, [type]" "Position of a value in a range";
    "MAX" "range, …" "Largest number";
    "MAXIFS" "max_range, range, criterion, …" "Largest number that matches";
    "MEDIAN" "range, …" "Middle number";
    "MID" "text, start, count" "Characters from the middle";
    "MIN" "range, …" "Smallest number";
    "MINIFS" "min_range, range, criterion, …" "Smallest number that matches";
    "MINUTE" "time" "Minute of a time";
    "MOD" "number, divisor" "Remainder after dividing";
    "MODE" "range, …" "Most common number";
    "MONTH" "date" "Month number";
    "MROUND" "number, multiple" "Rounds to the nearest multiple";
    "MULTINOMIAL" "number, …" "Arrangements of grouped items. For example, arrange one red, two blue and three green items.";
    "N" "value" "A number, or 0 for text";
    "NA" "" "The error #N/A";
    "NEGBINOM.DIST" "failures, successes, probability, cumulative" "Negative binomial probability. For example, count misses before three successes.";
    "NEGBINOMDIST" "failures, successes, probability" "Negative binomial probability. For example, count misses before three successes.";
    "NETWORKDAYS" "start, end, [holidays]" "Working days between two dates";
    "NETWORKDAYS.INTL" "start, end, [weekend], [holidays]" "Working days with a custom workweek. For example, count days when Friday and Saturday are off.";
    "NOMINAL" "effective_rate, periods_per_year" "Yearly rate without compound interest";
    "NORM.DIST" "number, mean, standard_deviation, cumulative" "Probability in a normal distribution";
    "NORM.INV" "probability, mean, standard_deviation" "Normal value at a probability";
    "NORM.S.DIST" "number, cumulative" "Probability in the standard normal distribution";
    "NORM.S.INV" "probability" "Standard normal value at a probability";
    "NORMDIST" "number, mean, standard_deviation, cumulative" "Probability in a normal distribution";
    "NORMINV" "probability, mean, standard_deviation" "Normal value at a probability";
    "NORMSDIST" "number" "Cumulative standard normal probability";
    "NORMSINV" "probability" "Standard normal value at a probability";
    "NOT" "condition" "Reverses true and false";
    "NOW" "" "Current date and time";
    "NPER" "rate, payment, present_value, [future_value], [at_start]" "Number of payments";
    "NPV" "rate, range, …" "Net present value of cash flows";
    "OCT2BIN" "number, [places]" "Turns an octal number into binary";
    "OCT2DEC" "number" "Turns an octal number into decimal";
    "OCT2HEX" "number, [places]" "Turns an octal number into hexadecimal";
    "ODD" "number" "Rounds away from zero to an odd number";
    "OR" "condition, …" "True when any condition is true";
    "PEARSON" "range1, range2" "How closely two sets of numbers follow each other";
    "PERCENTILE" "range, share" "The number a share of the way from smallest to largest";
    "PERCENTILE.EXC" "range, share" "A percentile between the ends of the data";
    "PERCENTRANK" "range, number, [significance]" "Position as a share of the data";
    "PERCENTRANK.EXC" "range, number, [significance]" "Position as a share, excluding the ends";
    "PERCENTRANK.INC" "range, number, [significance]" "Position as a share of the data";
    "PERMUT" "number, chosen" "Ways to choose some of a number of things in order";
    "PERMUTATIONA" "number, chosen" "Ordered choices with repetition. For example, make two-letter codes from three letters.";
    "PI" "" "3.14159…";
    "PMT" "rate, periods, present_value, [future_value], [at_start]" "Payment on a loan";
    "POISSON" "count, mean, cumulative" "Poisson probability. For example, model calls arriving in an hour.";
    "POISSON.DIST" "count, mean, cumulative" "Poisson probability. For example, model calls arriving in an hour.";
    "POWER" "number, power" "Raises to a power";
    "PPMT" "rate, period, periods, present_value, [future_value], [at_start]" "What one payment pays back";
    "PRODUCT" "range, …" "Multiplies the numbers";
    "PROPER" "text" "Capitalizes Each Word";
    "PV" "rate, periods, payment, [future_value], [at_start]" "Present value of an investment";
    "QUARTILE" "range, quarter" "The number a quarter, half or three quarters of the way up";
    "QUARTILE.EXC" "range, quarter" "A quarter of the data, excluding the ends";
    "QUOTIENT" "number, divisor" "Whole part of a division";
    "RADIANS" "angle" "Turns degrees into radians";
    "RAND" "" "Random number from 0 to 1";
    "RANDBETWEEN" "low, high" "Random whole number";
    "RANK" "number, range, [ascending]" "Position when sorted";
    "RANK.AVG" "number, range, [ascending]" "Position when sorted, averaging tied positions";
    "RATE" "periods, payment, present_value, [future_value], [at_start], [guess]" "Interest rate per period";
    "REDUCE" "initial, array, lambda" "Combines cells into one result";
    "REGEXEXTRACT" "text, pattern" "Extracts the first match or a single capture group. For example, get an order number with -(\\d+).";
    "REGEXMATCH" "text, pattern" "True when text matches a regular expression. For example, check an order code with ^ID-\\d+$; use (?i) to ignore case.";
    "REGEXREPLACE" "text, pattern, replacement" "Replaces every match. For example, use $1 to keep a capture group and $$ for a dollar sign.";
    "REPLACE" "text, start, count, replacement" "Replaces characters by position";
    "REPT" "text, times" "Repeats text";
    "RIGHT" "text, [count]" "The last characters";
    "ROMAN" "number, [form]" "Writes a number as a Roman numeral";
    "ROUND" "number, [places]" "Rounds to a number of places";
    "ROUNDDOWN" "number, [places]" "Rounds toward zero";
    "ROUNDUP" "number, [places]" "Rounds away from zero";
    "ROW" "[cell]" "Row number of a cell";
    "ROWS" "range" "Number of rows in a range";
    "RSQ" "y_range, x_range" "Share of variation explained by a straight line";
    "SCAN" "initial, array, lambda" "Keeps each step while combining cells";
    "SEARCH" "search, text, [start]" "Position of text, ignoring case";
    "SEC" "angle" "Reciprocal cosine of an angle in radians. For example, use a secant in a triangle.";
    "SECH" "number" "Hyperbolic secant. For example, find a reciprocal hyperbolic cosine.";
    "SECOND" "time" "Second of a time";
    "SEQUENCE" "rows, [columns], [start], [step]" "Makes rows and columns of consecutive numbers";
    "SERIESSUM" "number, first_power, step, coefficients" "Adds a power series. For example, use coefficients to estimate a curve.";
    "SIGN" "number" "1, 0 or −1";
    "SIN" "angle" "Sine of an angle in radians";
    "SINH" "number" "Hyperbolic sine";
    "SKEW" "range, …" "How unevenly a sample spreads around its mean";
    "SLN" "cost, salvage, life" "Even loss of value";
    "SLOPE" "y_range, x_range" "Steepness of the closest straight line";
    "SMALL" "range, n" "The nth smallest number";
    "SORT" "range, [column], [ascending], [by_column_or_column], …" "Sorts by one or more columns; four arguments can sort columns";
    "SORTBY" "range, by_range, [order], …" "Sorts rows by column ranges; 1 ascends and −1 descends";
    "SPARK" "range, …" "Draws the numbers as a small line";
    "SPLIT" "text, delimiter, [each_character], [remove_empty]" "Splits text into columns";
    "SQRT" "number" "Square root";
    "SQRTPI" "number" "Square root of a number times pi";
    "STANDARDIZE" "number, mean, standard_deviation" "Distance from the mean in standard deviations";
    "STDEV" "range, …" "Standard deviation of a sample";
    "STDEVP" "range, …" "Standard deviation of everything there is";
    "STEYX" "y_range, x_range" "Typical distance from the closest straight line";
    "STRIPDURATION" "duration" "In Tables Canvas, removes duration formatting and returns days. For example, use a time span as a plain number.";
    "SUBSTITUTE" "text, search, replacement, [occurrence]" "Replaces text";
    "SUBTOTAL" "function, range, …" "A total that leaves out filtered rows and other totals. Add 100 to the function number to skip hidden rows. For example, use SUBTOTAL(109,B2:B50) for visible sales.";
    "SUM" "range, …" "Adds the numbers";
    "SUMIF" "range, criterion, [sum_range]" "Adds the cells that match";
    "SUMIFS" "sum_range, range, criterion, …" "Adds the cells that match every criterion";
    "SUMPRODUCT" "range1, range2, …" "Multiplies ranges together, then adds";
    "SUMSQ" "range, …" "Adds the squares of the numbers";
    "SUMX2MY2" "range1, range2" "Adds differences of squares. For example, compare squared measurements.";
    "SUMX2PY2" "range1, range2" "Adds both sets of squares. For example, combine squared coordinates.";
    "SUMXMY2" "range1, range2" "Adds squared differences. For example, measure the error between forecasts and actual values.";
    "SWITCH" "value, case, result, …, [default]" "Matches a value against cases";
    "SYD" "cost, salvage, life, period" "Loss of value that slows down each year";
    "T" "value" "Text, or nothing for a number";
    "T.DIST" "number, degrees, cumulative" "Probability in Student’s t distribution";
    "T.DIST.2T" "number, degrees" "Probability in both tails of Student’s t distribution";
    "T.DIST.RT" "number, degrees" "Probability above a Student’s t value";
    "T.INV" "probability, degrees" "Student’s t value at a probability";
    "T.INV.2T" "probability, degrees" "Student’s t value for both tails";
    "TAKE" "range, rows, [columns]" "Keeps rows or columns from either end";
    "TAN" "angle" "Tangent of an angle in radians";
    "TANH" "number" "Hyperbolic tangent";
    "TEXT" "number, format" "Formats a number as text";
    "TEXTAFTER" "text, delimiter, [instance], [match], [match_end], [if_not_found]" "Text after a delimiter";
    "TEXTBEFORE" "text, delimiter, [instance], [match], [match_end], [if_not_found]" "Text before a delimiter";
    "TEXTJOIN" "separator, skip_empty, text, …" "Joins text with a separator";
    "TEXTSPLIT" "text, column_delimiter, [row_delimiter], [ignore_empty], [match], [pad]" "Splits text into rows and columns";
    "TIME" "hour, minute, second" "Makes a time of day";
    "TIMEVALUE" "text" "Turns text into a time of day";
    "TOCOL" "range, [ignore], [by_column]" "Reads into one column; ignore 1 for blanks, 2 for errors, 3 for both";
    "TODAY" "" "Today’s date";
    "TOROW" "range, [ignore], [by_column]" "Reads into one row; ignore 1 for blanks, 2 for errors, 3 for both";
    "TRANSPOSE" "range" "Turns rows into columns";
    "TRIM" "text" "Removes extra spaces";
    "TRIMMEAN" "range, proportion" "Mean after removing equal shares from both ends";
    "TRUNC" "number, [places]" "Cuts off decimals";
    "UNIQUE" "range, [by_column], [exactly_once]" "Keeps different rows or columns";
    "UPPER" "text" "Makes text uppercase";
    "VALUE" "text" "Turns text into a number";
    "VAR" "range, …" "Variance of a sample";
    "VARP" "range, …" "Variance of everything there is";
    "VLOOKUP" "value, range, column, [sorted]" "Finds a value in the first column";
    "VSTACK" "range, …" "Joins ranges above and below";
    "WEEKDAY" "date, [type]" "Day of the week, Sunday is 1";
    "WEEKNUM" "date, [type]" "Week of the year";
    "WEIBULL" "number, alpha, scale, cumulative" "Weibull probability or density. For example, model how long equipment lasts.";
    "WEIBULL.DIST" "number, alpha, scale, cumulative" "Weibull probability or density. For example, model how long equipment lasts.";
    "WORKDAY" "start, days, [holidays]" "The working day some working days away";
    "WORKDAY.INTL" "start, days, [weekend], [holidays]" "A date a number of working days away with a custom workweek. For example, plan around Friday and Saturday.";
    "WRAPCOLS" "vector, count, [pad]" "Wraps values down columns";
    "WRAPROWS" "vector, count, [pad]" "Wraps values across rows";
    "XIRR" "range, dates, [guess]" "Rate of return of dated cash flows";
    "XLOOKUP" "value, lookup_range, result_range, [if_missing], [match], [search]" "Finds a value and returns its cell, row or column";
    "XMATCH" "value, range, [match], [search]" "Positions of values, from either end";
    "XNPV" "rate, range, dates" "Net present value of dated cash flows";
    "XOR" "condition, …" "True when an odd number of conditions is true";
    "YEAR" "date" "Year of a date";
    "YEARFRAC" "start, end, [basis]" "Share of a year between two dates";
};

/// The newer names that Google Sheets and Excel know some functions by.
const ALSO: &[(&str, &str)] = &[
    ("CONFIDENCE", "CONFIDENCE.NORM"),
    ("COVAR", "COVARIANCE.P"),
    ("FORECAST.LINEAR", "FORECAST"),
    ("MODE.SNGL", "MODE"),
    ("NORMDIST", "NORM.DIST"),
    ("NORMINV", "NORM.INV"),
    ("NORMSINV", "NORM.S.INV"),
    ("PEARSON", "CORREL"),
    ("PERCENTILE.INC", "PERCENTILE"),
    ("PERCENTRANK.INC", "PERCENTRANK"),
    ("QUARTILE.INC", "QUARTILE"),
    ("RANK.EQ", "RANK"),
    ("STDEV.P", "STDEVP"),
    ("STDEV.S", "STDEV"),
    ("UNICHAR", "CHAR"),
    ("UNICODE", "CODE"),
    ("VAR.P", "VARP"),
    ("VAR.S", "VAR"),
    ("POW", "POWER"),
];

/// The function with this name.
pub fn find(name: &str) -> Option<&'static Function> {
    let known = ALSO.iter().find(|(also, _)| *also == name);
    let name = known.map_or(name, |(_, name)| name);
    FUNCTIONS.iter().find(|f| f.name == name)
}

pub(crate) fn proper(s: &str) -> String {
    let mut out = String::new();
    let mut start = true;
    for c in s.chars() {
        if start {
            out.extend(c.to_uppercase());
        } else {
            out.extend(c.to_lowercase());
        }
        start = !c.is_alphabetic();
    }
    out
}

const BAD: ErrorKind = ErrorKind::Value;

/// Most text one formula may build, so `REPT` can't exhaust memory.
const MAX_TEXT: usize = 32_768;

/// Evaluated arguments with typed access. `a.num(1)?` reads the second as a number.
pub(super) struct Args<'e, 'v> {
    pub(super) env: &'e Env<'v>,
    pub(super) args: &'e [Expr],
}

impl Args<'_, '_> {
    pub(super) fn grid(&self, i: usize) -> Res<Grid> {
        let arg = self.env.arg(self.args.get(i).ok_or(BAD)?);
        match arg {
            Arg::Val(Value::Err(e))
            | Arg::One(Computed {
                value: Value::Err(e),
                ..
            }) => Err(e),
            a => self.env.grid(&a),
        }
    }
    pub(super) fn len(&self) -> usize {
        self.args.len()
    }

    pub(super) fn has(&self, i: usize) -> bool {
        self.args
            .get(i)
            .is_some_and(|a| !matches!(a, Expr::Missing))
    }

    /// The scalar argument, errors included.
    pub(super) fn raw(&self, i: usize) -> Res<Value> {
        self.args.get(i).map(|e| self.env.eval(e)).ok_or(BAD)
    }

    pub(super) fn val(&self, i: usize) -> Res<Value> {
        match self.raw(i)? {
            Value::Err(e) => Err(e),
            v => Ok(v),
        }
    }

    pub(super) fn num(&self, i: usize) -> Res<f64> {
        self.raw(i)?.as_num()
    }

    pub(super) fn num_or(&self, i: usize, default: f64) -> Res<f64> {
        if self.has(i) {
            self.num(i)
        } else {
            Ok(default)
        }
    }

    /// A whole number that fits a count or a position.
    pub(super) fn int(&self, i: usize) -> Res<i64> {
        let n = self.num(i)?.floor();
        if n.abs() < 1e9 {
            Ok(n as i64)
        } else {
            Err(ErrorKind::Num)
        }
    }

    pub(super) fn text(&self, i: usize) -> Res<String> {
        Ok(self.raw(i)?.as_text()?.to_string())
    }

    pub(super) fn range(&self, i: usize) -> Res<Rect> {
        if let Some(Expr::Cached(_, Some(r))) = self.args.get(i) {
            return Ok(*r);
        }
        match self.args.get(i).map(|e| self.env.arg(e)) {
            Some(Arg::Range(r)) => Ok(r),
            Some(Arg::Val(Value::Err(e))) => Err(e),
            Some(Arg::One(Computed {
                value: Value::Err(e),
                ..
            })) => Err(e),
            _ => Err(BAD),
        }
    }

    /// The numbers in arguments `from..`. Text and booleans inside ranges are skipped; ones
    /// written as arguments are converted.
    pub(super) fn nums(&self, from: usize) -> Res<Vec<f64>> {
        let mut out = Vec::new();
        for e in self.args.iter().skip(from) {
            match self.env.arg(e) {
                Arg::Func(_) => return Err(BAD),
                Arg::Missing => out.push(0.0),
                Arg::Val(v) => out.push(v.as_num()?),
                Arg::One(c) => out.push(c.value.as_num()?),
                Arg::Grid(g) => {
                    for c in g.cells.iter() {
                        match c.value {
                            Value::Num(n) => out.push(n),
                            Value::Err(e) => return Err(e),
                            _ => {}
                        }
                    }
                }
                Arg::Range(r) => {
                    for (_, v) in self.env.filled(r) {
                        match v {
                            Value::Num(n) => out.push(*n),
                            Value::Err(e) => return Err(*e),
                            _ => {}
                        }
                    }
                }
            }
        }
        Ok(out)
    }

    /// Only the first `n` arguments.
    pub(super) fn first(&self, n: usize) -> Self {
        let (env, args) = (self.env, &self.args[..n.min(self.args.len())]);
        Self { env, args }
    }

    /// Only the arguments from the `n`th on.
    pub(super) fn last_from(&self, n: usize) -> Self {
        let (env, args) = (self.env, self.args.get(n..).unwrap_or(&[]));
        Self { env, args }
    }

    /// The points from a range of heights at `i` and one of positions after it. A point without
    /// a number on both sides is left out, or an error if `all` of them count.
    pub(super) fn pairs(&self, i: usize, all: bool) -> Res<Vec<(f64, f64)>> {
        let (ys, xs) = (self.range(i)?, self.range(i + 1)?);
        if (ys.cols(), ys.rows()) != (xs.cols(), xs.rows()) {
            return Err(ErrorKind::NA);
        }
        let error = |(_, x): (Pos, &Value)| match x {
            Value::Err(e) => Some(*e),
            _ => None,
        };
        if let Some(e) = self.env.filled(xs).find_map(error) {
            return Err(e);
        }
        let mut out = Vec::new();
        for (p, y) in self.env.filled(ys) {
            let at = Pos::new(
                p.col - ys.min.col + xs.min.col,
                p.row - ys.min.row + xs.min.row,
            );
            match (y, self.env.get(at)) {
                (Value::Err(e), _) => return Err(*e),
                (_, Value::Err(e)) => return Err(e),
                (Value::Num(y), Value::Num(x)) => out.push((x, *y)),
                _ if all => return Err(BAD),
                _ => {}
            }
        }
        Ok(out)
    }

    /// Every value from arguments `from..`, row by row, skipping empty cells.
    pub(super) fn values(&self, from: usize) -> Vec<Value> {
        let mut out = Vec::new();
        for e in self.args.iter().skip(from) {
            match self.env.arg(e) {
                Arg::Func(_) => out.push(Value::Err(BAD)),
                Arg::Missing => out.push(Value::Empty),
                Arg::Val(v) => out.push(v),
                Arg::One(c) => out.push(c.value),
                Arg::Grid(g) => out.extend(
                    g.cells
                        .iter()
                        .map(|c| c.value.clone())
                        .filter(|v| *v != Value::Empty),
                ),
                Arg::Range(r) => {
                    let mut cells: Vec<_> = self.env.filled(r).collect();
                    cells.sort_by_key(|(p, _)| (p.row, p.col));
                    out.extend(cells.into_iter().map(|(_, v)| v.clone()));
                }
            }
        }
        out
    }

    pub(super) fn bools(&self) -> Res<Vec<bool>> {
        let vals = self.values(0);
        let out: Vec<bool> = vals
            .iter()
            .filter(|v| !matches!(v, Value::Text(_)))
            .map(Value::as_bool)
            .collect::<Res<_>>()?;
        if out.is_empty() { Err(BAD) } else { Ok(out) }
    }

    /// How many offsets match every `range, criterion` pair. There can be millions of blank ones.
    fn count_matching(&self) -> Res<f64> {
        let shape = self.range(0)?;
        let hits = self.matching(0, None)?;
        let blank = (1..self.len()).step_by(2).try_fold(true, |all, i| {
            let criterion = Criterion::new(&self.val(i)?);
            Ok(all && criterion.matches(&Value::Empty))
        })?;
        if !blank {
            return Ok(hits.len() as f64);
        }
        // Whole columns and rows end with the last one in use.
        let open = shape.rows() >= MAX_ROWS || shape.cols() >= MAX_COLS;
        let all = if open {
            self.env.clip(shape)
        } else {
            Some(shape)
        };
        let all = all.map_or(0.0, |r| f64::from(r.cols()) * f64::from(r.rows()));
        Ok(all - self.obstacles(None)?.len() as f64 + hits.len() as f64)
    }

    /// Offsets where something is in the way of criteria that blank cells meet, or which `target`
    /// has something at.
    fn obstacles(&self, target: Option<Rect>) -> Res<Vec<(u32, u32)>> {
        let offset = |r: Rect, p: Pos| (p.col - r.min.col, p.row - r.min.row);
        let mut out = Vec::new();
        match target {
            Some(target) => {
                out.extend(
                    self.env
                        .occupied(target)
                        .into_iter()
                        .map(|p| offset(target, p)),
                );
            }
            None => {
                for i in (0..self.len()).step_by(2) {
                    let r = self.range(i)?;
                    out.extend(self.env.occupied(r).into_iter().map(|p| offset(r, p)));
                }
                out.sort_unstable();
                out.dedup();
            }
        }
        Ok(out)
    }

    /// The offsets matching every `range, criterion` pair from argument `from` on. If blank cells
    /// match, only those that can matter: where `target` has something, or one of the ranges.
    fn matching(&self, from: usize, target: Option<Rect>) -> Res<Vec<(u32, u32)>> {
        if self.len() <= from || !(self.len() - from).is_multiple_of(2) {
            return Err(BAD);
        }
        let mut pairs = Vec::new();
        for i in (from..self.len()).step_by(2) {
            pairs.push((self.range(i)?, Criterion::new(&self.val(i + 1)?)));
        }
        self.env.control(|| Ok(()))?;
        let shape = pairs[0].0;
        if pairs
            .iter()
            .any(|(r, _)| (r.cols(), r.rows()) != (shape.cols(), shape.rows()))
        {
            return Err(BAD);
        }
        let offset = |r: Rect, p: Pos| (p.col - r.min.col, p.row - r.min.row);
        let at = |r: Rect, o: (u32, u32)| Pos::new(r.min.col + o.0, r.min.row + o.1);
        // Start from a criterion only filled cells can meet when there is one.
        let lead = pairs.iter().position(|(_, c)| !c.matches(&Value::Empty));
        let hits: Vec<(u32, u32)> = match lead {
            Some(i) if self.env.trace.is_some() => self
                .env
                .occupied(pairs[i].0)
                .into_iter()
                .map(|p| offset(pairs[i].0, p))
                .collect(),
            Some(i) => {
                let (r, c) = &pairs[i];
                self.env
                    .filled(*r)
                    .filter(|(_, v)| c.matches(v))
                    .map(|(p, _)| offset(*r, p))
                    .collect()
            }
            None => {
                let far = |r: Rect| {
                    Rect::new(
                        r.min,
                        Pos::new(
                            (r.min.col + shape.cols() - 1).min(MAX_COLS.max(self.env.used.0) - 1),
                            (r.min.row + shape.rows() - 1).min(MAX_ROWS - 1),
                        ),
                    )
                };
                self.last_from(from).obstacles(target.map(far))?
            }
        };
        self.env.control(|| {
            Ok(hits
                .into_iter()
                .filter(|o| {
                    pairs
                        .iter()
                        .all(|(r, c)| self.env.meets(at(*r, *o), |v| c.matches(v)))
                })
                .collect())
        })
    }

    /// Use contributing cells for both the result and its format.
    fn conditional_result(&self, name: &str) -> Res<Computed> {
        if !matches!(self.len(), 2 | 3) {
            return Err(BAD);
        }
        let target = self.range(if self.len() == 3 { 2 } else { 0 })?;
        let hits = self.first(2).matching(0, Some(target))?;
        let format = hits
            .iter()
            .filter_map(|&(col, row)| self.env.offset_pos(target, col, row))
            .filter_map(|p| self.env.cell(p))
            .filter(|c| matches!(c.value, Value::Num(_)))
            .take(8)
            .map(|c| c.format)
            .find(|f| !matches!(f, Format::Auto | Format::Text) && !f.is_general())
            .unwrap_or_default();
        let ns = self.nums_at(target, hits)?;
        let value = if name == "SUMIF" {
            ns.iter().sum()
        } else {
            mean(&ns)?
        };
        Ok(Computed {
            value: Value::num(value),
            format,
        })
    }

    /// The numbers in `target` at the offsets that match.
    fn matched_nums(&self, target: Rect, from: usize) -> Res<Vec<f64>> {
        let shape = self.range(from)?;
        if (target.cols(), target.rows()) != (shape.cols(), shape.rows()) {
            return Err(BAD);
        }
        self.nums_at(target, self.matching(from, Some(target))?)
    }

    fn nums_at(&self, target: Rect, hits: Vec<(u32, u32)>) -> Res<Vec<f64>> {
        let mut out = Vec::new();
        let positions = hits
            .iter()
            .filter_map(|&(c, r)| self.env.offset_pos(target, c, r));
        if self.env.trace.is_some() {
            self.env
                .read_all(&positions.clone().map(Rect::cell).collect::<Vec<_>>());
        }
        for at in positions {
            match self.env.get(at) {
                Value::Num(n) => out.push(n),
                Value::Err(e) => return Err(e),
                _ => {}
            }
        }
        Ok(out)
    }

    /// The text of arguments `from..`, row by row, with `between` in between.
    pub(super) fn joined(&self, from: usize, between: &str, skip_empty: bool) -> Res<String> {
        let mut out = String::new();
        let mut first = true;
        let mut add = |v: &Value| {
            let text = v.as_text()?;
            if !(skip_empty && text.is_empty()) {
                out.push_str(if first { "" } else { between });
                out.push_str(&text);
                first = false;
            }
            check_len(out.len())
        };
        for e in self.args.iter().skip(from) {
            match self.env.arg(e) {
                Arg::Func(_) => return Err(BAD),
                Arg::Missing => add(&Value::Empty)?,
                Arg::Val(v) => add(&v)?,
                Arg::One(c) => add(&c.value)?,
                Arg::Grid(g) => g.cells.iter().try_for_each(|c| add(&c.value))?,
                // `A:A` ends with the last cell in use.
                // Blanks leave nothing without a separator. There can be millions of them.
                Arg::Range(r) if skip_empty || between.is_empty() => {
                    let mut cells: Vec<_> = self.env.filled(r).collect();
                    cells.sort_by_key(|(p, _)| (p.row, p.col));
                    cells.into_iter().try_for_each(|(_, v)| add(v))?;
                }
                Arg::Range(r) => {
                    let open = r.rows() >= MAX_ROWS || r.cols() >= MAX_COLS;
                    let r = if open { self.env.clip(r) } else { Some(r) };
                    for p in r.iter().flat_map(|r| r.iter()) {
                        add(&self.env.get(p))?;
                    }
                }
            }
        }
        Ok(out)
    }

    /// The cell some way along a row or a column.
    pub(super) fn along(&self, r: Rect, at: u32) -> Value {
        let (dc, dr) = if r.cols() == 1 { (0, at) } else { (at, 0) };
        match self.env.offset(r, dc, dr) {
            Value::Empty => Value::Num(0.0),
            v => v,
        }
    }

    /// The index of a value along a row or a column.
    pub(super) fn seek(&self, want: &Value, r: Rect, how: Seek) -> Res<u32> {
        if r.cols() != 1 && r.rows() != 1 {
            return Err(BAD);
        }
        let index = |p: Pos| p.row - r.min.row + p.col - r.min.col;
        let blank = |v: &Value| match v {
            Value::Empty => true,
            Value::Text(text) => text.is_empty(),
            _ => false,
        };
        if blank(want) {
            let mut blanks = r.iter().filter(|p| blank(&self.env.get(*p)));
            let found = if how.from_end {
                blanks.last()
            } else {
                blanks.next()
            };
            return self.env.control(|| found.map(index).ok_or(ErrorKind::NA));
        }
        let kind = std::mem::discriminant(want);
        let pattern = Criterion::equals(want);
        let cells = self
            .env
            .filled(r)
            .filter(|(_, v)| std::mem::discriminant(*v) == kind);
        let mut best: Option<(Pos, &Value)> = None;
        for (p, v) in cells {
            let order = v.compare(want);
            let fits = match how.kind {
                2 => pattern.matches(v),
                0 => order.is_eq(),
                1 => order.is_ge(),
                _ => order.is_le(),
            };
            // Nearer to the value wins, and then whichever comes first.
            let nearer = best.is_none_or(|(_, b)| match (how.kind, v.compare(b)) {
                (1, Ordering::Less) | (-1, Ordering::Greater) => true,
                (1 | -1, Ordering::Equal) | (0 | 2, _) => how.from_end,
                _ => false,
            });
            if fits && nearer {
                best = Some((p, v));
            }
        }
        self.env
            .control(|| best.map(|(p, _)| index(p)).ok_or(ErrorKind::NA))
    }

    /// The index of a value along a one-dimensional range. `approx` finds the last value not
    /// greater than it, in ascending data.
    pub(super) fn position(&self, want: &Value, r: Rect, approx: bool) -> Res<u32> {
        let vertical = r.cols() == 1;
        if !vertical && r.rows() != 1 {
            return Err(ErrorKind::NA);
        }
        let index = |p: Pos| {
            if vertical {
                p.row - r.min.row
            } else {
                p.col - r.min.col
            }
        };
        let kind = std::mem::discriminant(want);
        let mut cells = self
            .env
            .filled(r)
            .filter(|(_, v)| std::mem::discriminant(*v) == kind);
        let found = if approx {
            cells.take_while(|(_, v)| v.compare(want).is_le()).last()
        } else {
            let c = Criterion::equals(want);
            cells.find(|(_, v)| c.matches(v))
        };
        self.env
            .control(|| found.map(|(p, _)| index(p)).ok_or(ErrorKind::NA))
    }
}

/// How `XLOOKUP` and `XMATCH` look for a value.
pub(super) fn grid_seek(want: &Value, g: &Grid, kind: f64, search: f64) -> Res<usize> {
    if g.cols != 1 && g.rows() != 1 {
        return Err(BAD);
    }
    if let Value::Err(e) = want {
        return Err(*e);
    }
    let how = Seek::new(kind, search)?;
    let blank =
        |v: &Value| matches!(v, Value::Empty) || matches!(v, Value::Text(s) if s.is_empty());
    let pattern = Criterion::equals(want);
    let mut best: Option<(usize, &Value)> = None;
    for (i, c) in g.cells.iter().enumerate() {
        let v = &c.value;
        let fits = if blank(want) {
            blank(v)
        } else if std::mem::discriminant(want) != std::mem::discriminant(v) {
            false
        } else {
            match how.kind {
                2 => pattern.matches(v),
                0 => v.compare(want).is_eq(),
                1 => v.compare(want).is_ge(),
                _ => v.compare(want).is_le(),
            }
        };
        let nearer = best.is_none_or(|(_, b)| match (how.kind, v.compare(b)) {
            (1, Ordering::Less) | (-1, Ordering::Greater) => true,
            (1 | -1, Ordering::Equal) | (0 | 2, _) => how.from_end,
            _ => false,
        });
        if fits && nearer {
            best = Some((i, v));
        }
    }
    best.map(|(i, _)| i).ok_or(ErrorKind::NA)
}

#[derive(Clone, Copy)]
pub(super) struct Seek {
    /// The next smaller value will do (-1), or the next larger (1), or a pattern (2).
    kind: i8,
    from_end: bool,
}

impl Seek {
    pub(super) fn new(kind: f64, search: f64) -> Res<Self> {
        let known =
            [-1.0, 0.0, 1.0, 2.0].contains(&kind) && [-2.0, -1.0, 1.0, 2.0].contains(&search);
        // 2 and -2 only promise that the cells are sorted.
        let seek = Self {
            kind: kind as i8,
            from_end: search == -1.0,
        };
        known.then_some(seek).ok_or(BAD)
    }
}

/// A `COUNTIF`-style test: `">=10"`, `"<>done"`, `"a*"`, or a plain value to equal.
pub(crate) fn matches_criterion(value: &Value, criterion: &Value) -> bool {
    Criterion::new(criterion).matches(value)
}

pub(crate) fn different_criterion(value: &Value, criterion: &Value) -> bool {
    let c = Criterion::new(criterion);
    match (&c.want, value) {
        // Excel takes empty text for a blank cell with "", but not with "=" and "<>".
        (Value::Empty, Value::Text(s)) if s.is_empty() => {
            matches!(criterion, Value::Text(c) if !c.is_empty())
        }
        (Value::Num(_), Value::Text(s)) if c.op == Ordering3::Eq => s
            .parse::<f64>()
            .is_ok_and(|n| c.matches(value) != c.matches(&Value::Num(n))),
        _ => false,
    }
}

struct Criterion {
    op: Ordering3,
    want: Value,
    /// Its characters, and whether each stands for itself.
    pattern: Option<Vec<(char, bool)>>,
}

#[derive(Clone, Copy, PartialEq)]
enum Ordering3 {
    Eq,
    Ne,
    Lt,
    Le,
    Gt,
    Ge,
}

impl Criterion {
    fn new(v: &Value) -> Self {
        let Value::Text(s) = v else {
            return Self::equals(v);
        };
        let ops = [
            ("<>", Ordering3::Ne),
            ("<=", Ordering3::Le),
            (">=", Ordering3::Ge),
            ("<", Ordering3::Lt),
            (">", Ordering3::Gt),
            ("=", Ordering3::Eq),
        ];
        let (op, rest) = ops
            .into_iter()
            .find_map(|(p, op)| s.strip_prefix(p).map(|r| (op, r)))
            .unwrap_or((Ordering3::Eq, s));
        Self {
            op,
            ..Self::equals(&super::value::parse_literal(rest).0)
        }
    }

    fn equals(want: &Value) -> Self {
        let pattern = match want {
            Value::Text(s) if s.contains(['*', '?', '~']) => Some(pattern(&s.to_lowercase())),
            _ => None,
        };
        Self {
            op: Ordering3::Eq,
            want: want.clone(),
            pattern,
        }
    }

    fn matches(&self, v: &Value) -> bool {
        let same = match (&self.pattern, v) {
            (Some(p), Value::Text(s)) => wildcard(p, &s.to_lowercase().chars().collect::<Vec<_>>()),
            (Some(_), _) => false,
            (None, v)
                if matches!(v, Value::Empty) || matches!(v, Value::Text(s) if s.is_empty()) =>
            {
                matches!(&self.want, Value::Empty)
                    || matches!(&self.want, Value::Text(s) if s.is_empty())
            }
            (None, _) => {
                std::mem::discriminant(v) == std::mem::discriminant(&self.want)
                    && v.compare(&self.want).is_eq()
            }
        };
        let ordered = |f: fn(Ordering) -> bool| {
            std::mem::discriminant(v) == std::mem::discriminant(&self.want)
                && f(v.compare(&self.want))
        };
        match self.op {
            Ordering3::Eq => same,
            Ordering3::Ne => !same,
            Ordering3::Lt => ordered(Ordering::is_lt),
            Ordering3::Le => ordered(Ordering::is_le),
            Ordering3::Gt => ordered(Ordering::is_gt),
            Ordering3::Ge => ordered(Ordering::is_ge),
        }
    }
}

/// `~*`, `~?` and `~~` stand for the second character itself.
fn pattern(text: &str) -> Vec<(char, bool)> {
    let mut out = Vec::new();
    let mut chars = text.chars().peekable();
    while let Some(c) = chars.next() {
        match chars.next_if(|next| c == '~' && "*?~".contains(*next)) {
            Some(next) => out.push((next, true)),
            None => out.push((c, !"*?".contains(c))),
        }
    }
    out
}

/// Whether text contains a pattern in which `*` and `?` stand for others, whatever its case.
pub(crate) fn contains(text: &str, part: &str) -> bool {
    let mut p = pattern(&part.to_lowercase());
    p.insert(0, ('*', false));
    p.push(('*', false));
    wildcard(&p, &text.to_lowercase().chars().collect::<Vec<_>>())
}

/// `*` matches any run and `?` any one character.
fn wildcard(p: &[(char, bool)], s: &[char]) -> bool {
    let (mut i, mut j) = (0, 0);
    let mut star: Option<(usize, usize)> = None;
    while j < s.len() {
        if i < p.len() && p[i] == ('*', false) {
            star = Some((i, j));
            i += 1;
        } else if i < p.len() && (p[i] == ('?', false) || p[i] == (s[j], true)) {
            i += 1;
            j += 1;
        } else if let Some((si, sj)) = star {
            i = si + 1;
            j = sj + 1;
            star = Some((si, sj + 1));
        } else {
            return false;
        }
    }
    p[i..].iter().all(|c| *c == ('*', false))
}

pub(super) fn mean(ns: &[f64]) -> Res<f64> {
    if ns.is_empty() {
        Err(ErrorKind::Div0)
    } else {
        Ok(ns.iter().sum::<f64>() / ns.len() as f64)
    }
}

/// Measure from the first value so equal decimals have no rounding spread.
pub(super) fn center(ns: &[f64]) -> Res<(f64, f64)> {
    let first = *ns.first().ok_or(ErrorKind::Div0)?;
    let mean = ns.iter().map(|n| n - first).sum::<f64>() / ns.len() as f64;
    Ok((first, mean))
}

/// The number in the middle, or halfway between the two there.
pub(crate) fn median(ns: Vec<f64>) -> Res<f64> {
    let ns = sorted(ns);
    let mid = ns.len() / 2;
    match ns.len() {
        0 => Err(ErrorKind::Num),
        n if n % 2 == 1 => Ok(ns[mid]),
        _ => Ok((ns[mid - 1] + ns[mid]) / 2.0),
    }
}

pub(crate) fn variance(ns: &[f64]) -> Res<f64> {
    if ns.len() < 2 {
        return Err(ErrorKind::Div0);
    }
    let (first, mean) = center(ns)?;
    Ok(ns.iter().map(|n| ((n - first) - mean).powi(2)).sum::<f64>() / (ns.len() - 1) as f64)
}

/// Few enough numbers to draw in a cell, keeping the highs and lows of long runs.
fn thin(ns: Vec<f64>) -> Vec<f64> {
    const PARTS: usize = 100;
    if ns.len() <= 2 * PARTS {
        return ns;
    }
    let mut out = Vec::with_capacity(2 * PARTS + 1);
    for part in ns.chunks(ns.len().div_ceil(PARTS)) {
        let at = |i: &usize, j: &usize| part[*i].total_cmp(&part[*j]);
        let lo = (0..part.len()).min_by(at).unwrap_or(0);
        let hi = (0..part.len()).max_by(at).unwrap_or(0);
        out.extend([part[lo.min(hi)], part[lo.max(hi)]]);
    }
    out.push(ns[ns.len() - 1]);
    out
}

pub(super) fn sorted(mut ns: Vec<f64>) -> Vec<f64> {
    ns.sort_by(f64::total_cmp);
    ns
}

/// The digits of a number that someone wrote down, and their power of ten: whole numbers, and
/// decimals of up to 11 digits. None for others, since a third, a quarter of an hour or a bill split
/// in 31 parts has many more, and the last ones of a sum are noise.
pub(crate) fn digits(n: f64) -> Option<(i128, i32)> {
    if n.fract() == 0.0 && n.abs() < 9e15 {
        return Some((n as i128, 0));
    }
    let text = format!("{n:e}");
    let (digits, power) = text.split_once('e')?;
    let places = digits.split_once('.').map_or(0, |(_, after)| after.len());
    let digits: i128 = digits.replace('.', "").parse().ok()?;
    let power = power.parse::<i32>().ok()? - places as i32;
    (digits.abs() < 100_000_000_000).then_some((digits, power))
}

/// A division on paper: how often `by` goes into `n`, rounded down, and what is left. So 0.1 goes
/// three times into 0.3, and nothing is left.
fn divided(n: f64, by: f64) -> Option<(i128, f64)> {
    let ((n, a), (step, b)) = digits(n).zip(digits(by).filter(|(step, _)| *step != 0))?;
    let power = a.min(b);
    let scaled = |digits: i128, own: i32| {
        digits.checked_mul(10i128.checked_pow(u32::try_from(own - power).ok()?)?)
    };
    let (n, step) = (
        scaled(n, a)?.checked_mul(step.signum())?,
        scaled(step, b)?.abs(),
    );
    let left = format!("{}e{power}", n.rem_euclid(step))
        .parse::<f64>()
        .ok()?;
    Some((n.div_euclid(step), left * by.signum() + 0.0))
}

/// The whole numbers below and above `q`, which is `n / step`, the same if it is one. Less than a
/// billionth doesn't count: sixty times 0.1 is 5.999999999999995 in a sum.
pub(crate) fn around(q: f64, n: f64, step: f64) -> [f64; 2] {
    match divided(n, step) {
        Some((times, left)) => [times as f64, (times + i128::from(left != 0.0)) as f64],
        None if (q - q.round()).abs() < 1e-9 || !q.is_finite() => [q.round(); 2],
        None => [q.floor(), q.ceil()],
    }
}

/// `times * step` on paper: three times 0.1 is 0.3 and not 0.30000000000000004.
fn multiple(times: f64, step: f64) -> f64 {
    let exact = digits(step)
        .filter(|_| times.abs() < 9e15)
        .and_then(|(digits, power)| {
            let digits = digits.checked_mul(times as i128)?;
            format!("{digits}e{power}").parse().ok()
        });
    exact.unwrap_or(times * step)
}

/// A division without decimals, and what is left, with the sign of `by`.
pub(super) fn division(n: f64, by: f64) -> (f64, f64) {
    match divided(n, by) {
        Some((times, left)) => {
            let up = i128::from(times < 0 && left != 0.0);
            ((times + up) as f64, left)
        }
        None => ((n / by).trunc(), n - by * (n / by).floor()),
    }
}

/// Rounds in one direction at `places` decimals.
fn round_toward(n: f64, places: f64, away: bool) -> f64 {
    let places = places.clamp(-300.0, 300.0) as i32;
    let scale = 10f64.powi(places);
    let q = n.abs() * scale;
    if !q.is_finite() {
        return n;
    }
    n.signum() * around(q, n.abs(), 10f64.powi(-places))[usize::from(away)] / scale
}

fn civil(serial: f64) -> Res<(i64, i64, i64)> {
    date::civil(serial).ok_or(ErrorKind::Num)
}

/// The same day `months` later, or the month's last day when it is shorter.
pub(super) fn add_months(serial: f64, months: i64) -> Res<f64> {
    let (y, m, d) = civil(serial)?;
    let m0 = y * 12 + m - 1 + months;
    let (y, m) = (m0.div_euclid(12), m0.rem_euclid(12) + 1);
    Ok(date::serial(y, m, d.min(date::days_in_month(y, m))))
}

pub(super) fn check_len(n: usize) -> Res<()> {
    if n > MAX_TEXT { Err(BAD) } else { Ok(()) }
}

pub(super) fn computed(env: &Env<'_>, name: &str, args: &[Expr]) -> Res<Computed> {
    if matches!(name, "SUBTOTAL" | "AGGREGATE") {
        return super::totals::compute(env, name, args);
    }
    if find(name).is_none() {
        return Err(ErrorKind::Name);
    }
    let ranges = matches!(name, "COUNTBLANK" | "SUMPRODUCT" | "ROW" | "COLUMN")
        || matches!(name, "INDEX" | "MATCH" | "XMATCH" | "LOOKUP")
        || matches!(name, "VLOOKUP" | "HLOOKUP" | "XLOOKUP")
        || matches!(name, "CORREL" | "SLOPE" | "INTERCEPT")
        || matches!(name, "FORECAST" | "RSQ" | "STEYX" | "XIRR" | "XNPV")
        || matches!(name, "COVARIANCE.P" | "COVARIANCE.S")
        || name.ends_with("IF")
        || name.ends_with("IFS");
    let (mut cached, mut values, mut used) = (args.to_vec(), None, env.used);
    let mut left = MAX_COLS;
    for (i, e) in args.iter().enumerate() {
        if name == "XLOOKUP" && i == 3
            || matches!(
                e,
                Expr::Ref(_)
                    | Expr::Num(_)
                    | Expr::Str(_)
                    | Expr::Bool(_)
                    | Expr::Err(_)
                    | Expr::Missing
                    | Expr::Cached(_, _)
            )
        {
            continue;
        }
        let arg = env.arg(e);
        let arg = match arg {
            Arg::Val(value) => Arg::One(Computed {
                value,
                format: env.format_of(e),
            }),
            a => a,
        };
        let rect = if ranges && matches!(arg, Arg::Grid(_)) {
            let g = env.grid(&arg)?;
            let r = Rect::new(Pos::new(left, 0), Pos::new(left + g.cols - 1, g.rows() - 1));
            let values = values.get_or_insert_with(BTreeMap::new);
            values.extend(
                g.cells
                    .iter()
                    .cloned()
                    .enumerate()
                    .map(|(i, c)| (Pos::new(left + i as u32 % g.cols, i as u32 / g.cols), c)),
            );
            used = (r.max.col + 1, used.1.max(g.rows()));
            left = used.0;
            Some(r)
        } else {
            None
        };
        cached[i] = Expr::Cached(arg, rect);
    }
    let env = Env {
        scratch: values.as_ref().or(env.scratch),
        used,
        ..env.clone()
    };
    if env.trace.is_some() && matches!(name, "SUMIF" | "AVERAGEIF") {
        return Args {
            env: &env,
            args: &cached,
        }
        .conditional_result(name);
    }
    if name == "XLOOKUP" {
        return words::xlookup(&Args {
            env: &env,
            args: &cached,
        });
    }
    let value = call(&env, name, &cached)?;
    let format = env.format_of(&Expr::Call(name.into(), cached));
    Ok(Computed { value, format })
}

pub fn call(env: &Env<'_>, name: &str, args: &[Expr]) -> Res<Value> {
    let a = Args { env, args };
    let num = |n: f64| Ok(Value::num(n));
    let count = |n: usize| Ok(Value::Num(n as f64));
    let text = |s: String| {
        check_len(s.len())?;
        Ok(Value::text(s))
    };
    match name {
        "ADDRESS" | "FORMULATEXT" => super::indirection::call(env, name, args),
        "GETPIVOTDATA" => super::pivot::get(env, args).map(|c| c.value),
        // Totals
        "SUM" => num(a.nums(0)?.iter().sum()),
        "PRODUCT" => {
            let ns = a.nums(0)?;
            num(if ns.is_empty() {
                0.0
            } else {
                ns.iter().product()
            })
        }
        "AVERAGE" => num(mean(&a.nums(0)?)?),
        "MIN" => num(a.nums(0)?.into_iter().reduce(f64::min).unwrap_or(0.0)),
        "MAX" => num(a.nums(0)?.into_iter().reduce(f64::max).unwrap_or(0.0)),
        "COUNT" => count(
            a.values(0)
                .iter()
                .filter(|v| matches!(v, Value::Num(_)))
                .count(),
        ),
        "COUNTA" => count(a.values(0).len()),
        "COUNTBLANK" => {
            let r = a.range(0)?;
            let filled = env
                .filled(r)
                .filter(|(_, v)| !matches!(v, Value::Text(s) if s.is_empty()))
                .count();
            num(f64::from(r.cols()) * f64::from(r.rows()) - filled as f64)
        }
        "MEDIAN" => num(median(a.nums(0)?)?),
        "MODE" => {
            let ns = a.nums(0)?;
            let mut seen: HashMap<u64, usize> = HashMap::new();
            for n in &ns {
                *seen.entry((n + 0.0).to_bits()).or_default() += 1;
            }
            let mut best: Option<(f64, usize)> = None;
            for &n in &ns {
                let c = seen[&(n + 0.0).to_bits()];
                if c > best.map_or(1, |b| b.1) {
                    best = Some((n, c));
                }
            }
            best.map(|b| Value::Num(b.0)).ok_or(ErrorKind::NA)
        }
        "SPARK" => Ok(Value::Spark(thin(a.nums(0)?).into())),
        "VAR" => num(variance(&a.nums(0)?)?),
        "STDEV" => num(variance(&a.nums(0)?)?.sqrt()),
        "LARGE" | "SMALL" => {
            let r = Args {
                env,
                args: &args[..args.len().min(1)],
            };
            let mut ns = sorted(r.nums(0)?);
            if name == "LARGE" {
                ns.reverse();
            }
            let i = a.int(1)?;
            if i < 1 {
                Err(ErrorKind::Num)
            } else {
                ns.get(i as usize - 1)
                    .map(|n| Value::Num(*n))
                    .ok_or(ErrorKind::Num)
            }
        }
        "RANK" | "RANK.AVG" => {
            if name == "RANK.AVG" && !(2..=3).contains(&a.len()) {
                return Err(BAD);
            }
            let n = a.num(0)?;
            let ascending = a.num_or(2, 0.0)? != 0.0;
            let r = Args {
                env,
                args: args.get(1..2).ok_or(BAD)?,
            };
            let ns = r.nums(0)?;
            if !ns.contains(&n) {
                return Err(ErrorKind::NA);
            }
            let rank = 1 + ns
                .iter()
                .filter(|m| if ascending { **m < n } else { **m > n })
                .count();
            num(rank as f64
                + if name == "RANK.AVG" {
                    (ns.iter().filter(|m| **m == n).count() - 1) as f64 / 2.0
                } else {
                    0.0
                })
        }
        "SUMPRODUCT" => {
            let rects: Vec<Rect> = (0..a.len()).map(|i| a.range(i)).collect::<Res<_>>()?;
            let first = *rects.first().ok_or(BAD)?;
            if rects
                .iter()
                .any(|r| (r.cols(), r.rows()) != (first.cols(), first.rows()))
            {
                return Err(BAD);
            }
            env.read_all(&rects);
            for r in &rects {
                if let Some(error) = env.filled(*r).find_map(|(_, value)| match value {
                    Value::Err(error) => Some(*error),
                    _ => None,
                }) {
                    return Err(error);
                }
            }
            let mut sum = 0.0;
            for (p, _) in env.filled(first) {
                let (dc, dr) = (p.col - first.min.col, p.row - first.min.row);
                let mut product = 1.0;
                for r in &rects {
                    product *= match env.get(Pos::new(r.min.col + dc, r.min.row + dr)) {
                        Value::Num(n) => n,
                        Value::Err(e) => return Err(e),
                        _ => 0.0,
                    };
                }
                sum += product;
            }
            num(sum)
        }

        // Conditional totals
        "COUNTIF" if a.len() == 2 => num(a.count_matching()?),
        "COUNTIFS" => num(a.count_matching()?),
        "SUMIF" | "AVERAGEIF" if matches!(a.len(), 2 | 3) => {
            if env.trace.is_some() {
                return a.conditional_result(name).map(|c| c.value);
            }
            let target = a.range(if a.len() == 3 { 2 } else { 0 })?;
            let hits = Args {
                env,
                args: &args[..2],
            }
            .matching(0, Some(target))?;
            let ns = a.nums_at(target, hits)?;
            num(if name == "SUMIF" {
                ns.iter().sum()
            } else {
                mean(&ns)?
            })
        }
        "SUMIFS" => num(a.matched_nums(a.range(0)?, 1)?.iter().sum()),
        "AVERAGEIFS" => num(mean(&a.matched_nums(a.range(0)?, 1)?)?),
        "MINIFS" => num(a
            .matched_nums(a.range(0)?, 1)?
            .into_iter()
            .reduce(f64::min)
            .unwrap_or(0.0)),
        "MAXIFS" => num(a
            .matched_nums(a.range(0)?, 1)?
            .into_iter()
            .reduce(f64::max)
            .unwrap_or(0.0)),

        // Arithmetic
        "ABS" => num(a.num(0)?.abs()),
        "SIGN" => {
            let n = a.num(0)?;
            num(if n == 0.0 { 0.0 } else { n.signum() })
        }
        "INT" => {
            let n = a.num(0)?;
            num(around(n, n, 1.0)[0])
        }
        "ROUND" => num(round_half_up(
            a.num(0)?,
            a.num_or(1, 0.0)?.clamp(-300.0, 300.0) as i32,
        )),
        "ROUNDUP" => num(round_toward(a.num(0)?, a.num_or(1, 0.0)?, true)),
        "ROUNDDOWN" | "TRUNC" => num(round_toward(a.num(0)?, a.num_or(1, 0.0)?, false)),
        "CEILING" | "FLOOR" | "CEILING.MATH" | "FLOOR.MATH" => {
            let (n, step) = (a.num(0)?, a.num_or(1, 1.0)?.abs());
            if step == 0.0 {
                return num(0.0);
            }
            let other = name.ends_with("MATH") && n < 0.0 && a.num_or(2, 0.0)? != 0.0;
            let up = name.starts_with("CEILING") != other;
            num(multiple(around(n / step, n, step)[usize::from(up)], step))
        }
        "MOD" => {
            let (n, d) = (a.num(0)?, a.num(1)?);
            if d == 0.0 {
                Err(ErrorKind::Div0)
            } else {
                num(division(n, d).1)
            }
        }
        "SQRT" => num(a.num(0)?.sqrt()),
        "POWER" => num(a.num(0)?.powf(a.num(1)?)),
        "EXP" => num(a.num(0)?.exp()),
        "LN" => num(a.num(0)?.ln()),
        "LOG10" => num(a.num(0)?.log10()),
        "LOG" => {
            let base = a.num_or(1, 10.0)?;
            num(if base == 10.0 {
                a.num(0)?.log10()
            } else {
                a.num(0)?.ln() / base.ln()
            })
        }
        "PI" => num(std::f64::consts::PI),
        "SIN" => num(a.num(0)?.sin()),
        "COS" => num(a.num(0)?.cos()),
        "TAN" => num(a.num(0)?.tan()),
        "RAND" => num(random(env)),
        "RANDBETWEEN" => {
            let (lo, hi) = (a.num(0)?.ceil(), a.num(1)?.floor());
            if lo > hi {
                Err(ErrorKind::Num)
            } else {
                num(lo + (random(env) * (hi - lo + 1.0)).floor())
            }
        }

        // Logic
        "IF" => {
            let branch = if env.control(|| a.val(0))?.as_bool()? {
                1
            } else {
                2
            };
            if branch == 2 && a.len() < 3 {
                Ok(Value::Bool(false))
            } else {
                zero_if_empty(a.raw(branch)?)
            }
        }
        "IFS" => {
            for i in (0..a.len()).step_by(2) {
                if env.control(|| a.val(i))?.as_bool()? {
                    return zero_if_empty(a.raw(i + 1)?);
                }
            }
            Err(ErrorKind::NA)
        }
        "SWITCH" => {
            let v = env.control(|| a.val(0))?;
            let mut i = 1;
            while i + 1 < a.len() {
                if env.control(|| a.val(i))?.compare(&v).is_eq() {
                    return a.raw(i + 1);
                }
                i += 2;
            }
            if i < a.len() {
                a.raw(i)
            } else {
                Err(ErrorKind::NA)
            }
        }
        "AND" => Ok(Value::Bool(a.bools()?.into_iter().all(|b| b))),
        "OR" => Ok(Value::Bool(a.bools()?.into_iter().any(|b| b))),
        "NOT" => Ok(Value::Bool(!a.val(0)?.as_bool()?)),
        "IFERROR" => match env.control(|| a.raw(0))? {
            Value::Err(_) => a.raw(1),
            v => zero_if_empty(v),
        },
        "IFNA" => match env.control(|| a.raw(0))? {
            Value::Err(ErrorKind::NA) => a.raw(1),
            v => zero_if_empty(v),
        },
        "NA" => Err(ErrorKind::NA),
        "ISBLANK" => Ok(Value::Bool(a.raw(0)? == Value::Empty)),
        "ISNUMBER" => Ok(Value::Bool(matches!(a.raw(0)?, Value::Num(_)))),
        "ISTEXT" => Ok(Value::Bool(matches!(a.raw(0)?, Value::Text(_)))),
        "ISERROR" => Ok(Value::Bool(matches!(a.raw(0)?, Value::Err(_)))),

        // Lookup
        "VLOOKUP" | "HLOOKUP" => {
            let vertical = name == "VLOOKUP";
            let (want, r, index) = (a.val(0)?, a.range(1)?, a.int(2)?);
            let approx = if a.has(3) { a.val(3)?.as_bool()? } else { true };
            let span = if vertical { r.cols() } else { r.rows() };
            if index < 1 {
                return Err(BAD);
            }
            if index > i64::from(span) {
                return Err(ErrorKind::Ref);
            }
            let k = index as u32 - 1;
            let (keys, at): (Rect, fn(Rect, u32, u32) -> Pos) = if vertical {
                (
                    Rect::new(r.min, Pos::new(r.min.col, r.max.row)),
                    |r, i, k| Pos::new(r.min.col + k, r.min.row + i),
                )
            } else {
                (
                    Rect::new(r.min, Pos::new(r.max.col, r.min.row)),
                    |r, i, k| Pos::new(r.min.col + i, r.min.row + k),
                )
            };
            let i = a.position(&want, keys, approx)?;
            zero_if_empty(env.get(at(r, i, k)))
        }
        "MATCH" => {
            let (want, r) = (a.val(0)?, a.range(1)?);
            let kind = a.num_or(2, 1.0)?;
            if kind >= 0.0 {
                return num(f64::from(a.position(&want, r, kind > 0.0)?) + 1.0);
            }
            // Descending data: the last value not less than it.
            let last = env
                .filled(r)
                .take_while(|(_, v)| v.compare(&want).is_ge())
                .last();
            let (p, _) = last.ok_or(ErrorKind::NA)?;
            num(f64::from(p.row - r.min.row + p.col - r.min.col) + 1.0)
        }
        "INDEX" => {
            let r = a.range(0)?;
            let (row, col) = if a.has(2) || r.rows() > 1 {
                (a.int(1)?, if a.has(2) { a.int(2)? } else { 1 })
            } else {
                (1, a.int(1)?)
            };
            env.control(|| Ok(()))?;
            if row < 1 || col < 1 || row > i64::from(r.rows()) || col > i64::from(r.cols()) {
                return Err(ErrorKind::Ref);
            }
            zero_if_empty(env.get(Pos::new(
                r.min.col + col as u32 - 1,
                r.min.row + row as u32 - 1,
            )))
        }
        "CHOOSE" => {
            let i = env.control(|| a.int(0))?;
            if i < 1 || i as usize >= a.len() {
                Err(BAD)
            } else {
                a.raw(i as usize)
            }
        }
        "ROW" => num(f64::from(if a.has(0) {
            a.range(0)?.min.row
        } else {
            env.at.row
        }) + 1.0),
        "COLUMN" => num(f64::from(if a.has(0) {
            a.range(0)?.min.col
        } else {
            env.at.col
        }) + 1.0),
        "ROWS" | "COLUMNS" => {
            let arg = env.arg(args.first().ok_or(BAD)?);
            let (cols, rows) = if let Arg::Range(r) = arg {
                (r.cols(), r.rows())
            } else {
                let g = a.grid(0)?;
                (g.cols, g.rows())
            };
            num(f64::from(if name == "ROWS" { rows } else { cols }))
        }

        // Text
        "HYPERLINK" => {
            if !(1..=2).contains(&a.len()) {
                return Err(BAD);
            }
            let url = a.text(0)?;
            let label = if a.has(1) { a.text(1)? } else { url.clone() };
            *env.link.borrow_mut() = Some(url.into());
            Ok(Value::text(label))
        }
        "CONCAT" | "CONCATENATE" => {
            let mut out = String::new();
            for v in a.values(0) {
                out.push_str(&v.as_text()?);
                check_len(out.len())?;
            }
            text(out)
        }
        "LEFT" | "RIGHT" => {
            let s: Vec<char> = a.text(0)?.chars().collect();
            let n = if a.has(1) { a.int(1)? } else { 1 };
            let n = usize::try_from(n).map_err(|_| BAD)?.min(s.len());
            text(
                if name == "LEFT" {
                    &s[..n]
                } else {
                    &s[s.len() - n..]
                }
                .iter()
                .collect(),
            )
        }
        "MID" => {
            let (start, n) = (a.int(1)?, a.int(2)?);
            if start < 1 || n < 0 {
                return Err(BAD);
            }
            text(
                a.text(0)?
                    .chars()
                    .skip(start as usize - 1)
                    .take(n as usize)
                    .collect(),
            )
        }
        "LEN" => count(a.text(0)?.chars().count()),
        "UPPER" => text(a.text(0)?.to_uppercase()),
        "LOWER" => text(a.text(0)?.to_lowercase()),
        "PROPER" => text(proper(&a.text(0)?)),
        "TRIM" => text(a.text(0)?.split_whitespace().collect::<Vec<_>>().join(" ")),
        "REPT" => {
            let (s, n) = (a.text(0)?, usize::try_from(a.int(1)?).map_err(|_| BAD)?);
            check_len(s.len().saturating_mul(n))?;
            text(s.repeat(n))
        }
        "FIND" | "SEARCH" => {
            let (what, s) = (a.text(0)?, a.text(1)?);
            let start = if a.has(2) { a.int(2)? } else { 1 };
            if start < 1 {
                return Err(BAD);
            }
            let skip = start as usize - 1;
            let rest: Vec<_> = s.chars().skip(skip).collect();
            if rest.is_empty() && !(skip == 0 && s.is_empty()) {
                return Err(BAD);
            }
            let at = if name == "SEARCH" {
                super::search::find(&pattern(&what), &rest).ok_or(BAD)?
            } else {
                let rest: String = rest.iter().collect();
                let at = rest.find(&what).ok_or(BAD)?;
                rest[..at].chars().count()
            };
            count(skip + at + 1)
        }
        "EXACT" => Ok(Value::Bool(a.text(0)? == a.text(1)?)),
        "VALUE" => num(a.val(0)?.as_num()?),
        "TEXT" => {
            let v = a.val(0)?;
            let pat = a.text(1)?;
            match v.as_num() {
                Ok(n) => text(pattern::text(n, &pat)),
                Err(_) => text(v.as_text()?.to_string()),
            }
        }

        // Dates
        "TODAY" => num(env.now.floor()),
        "NOW" => num(env.now),
        "DATE" => {
            let (y, m, d) = (a.int(0)?, a.int(1)?, a.int(2)?);
            let y = if (0..1900).contains(&y) { y + 1900 } else { y };
            if y.abs() > 9999 || m.abs() > 120_000 {
                return Err(ErrorKind::Num);
            }
            let s = date::serial(y, m, d);
            civil(s)?;
            num(s)
        }
        "YEAR" => num(civil(a.num(0)?)?.0 as f64),
        "MONTH" => num(civil(a.num(0)?)?.1 as f64),
        "DAY" => num(civil(a.num(0)?)?.2 as f64),
        "WEEKDAY" => {
            let day = date::weekday(a.num(0)?);
            match a.num_or(1, 1.0)? as i64 {
                1 => num((day + 1) as f64),
                2 => num(((day + 6) % 7 + 1) as f64),
                3 => num(((day + 6) % 7) as f64),
                _ => Err(ErrorKind::Num),
            }
        }
        "DAYS" => num(a.num(0)?.floor() - a.num(1)?.floor()),
        "EDATE" => num(add_months(a.num(0)?, a.int(1)?)?),
        "EOMONTH" => {
            let (y, m, _) = civil(add_months(a.num(0)?, a.int(1)?)?)?;
            num(date::serial(y, m + 1, 0))
        }
        // Known by name but called with the wrong number of arguments.
        "COUNTIF" | "SUMIF" | "AVERAGEIF" => Err(BAD),
        _ => maths::call(&a, name)
            .or_else(|| super::everyday::call(&a, name))
            .or_else(|| {
                matches!(name, "SUBTOTAL" | "AGGREGATE")
                    .then(|| super::totals::compute(env, name, args).map(|c| c.value))
            })
            .or_else(|| engineering::call(&a, name))
            .or_else(|| statistics::call(&a, name))
            .or_else(|| super::distributions::call(&a, name))
            .or_else(|| super::probability::call(&a, name))
            .or_else(|| calendar::call(&a, name))
            .or_else(|| super::durations::call(&a, name))
            .or_else(|| super::workdays::call(&a, name))
            .or_else(|| words::call(&a, name))
            .or_else(|| super::regex::call(&a, name))
            .or_else(|| money::call(&a, name))
            .unwrap_or(Err(ErrorKind::Name)),
    }
}

/// A formula that lands on an empty cell reads 0, as `=A1` does.
fn zero_if_empty(v: Value) -> Res<Value> {
    Ok(if v == Value::Empty {
        Value::Num(0.0)
    } else {
        v
    })
}

fn random(env: &Env<'_>) -> f64 {
    let mut x = env.seed.get() | 1;
    x ^= x << 13;
    x ^= x >> 7;
    x ^= x << 17;
    env.seed.set(x);
    (x >> 11) as f64 / (1u64 << 53) as f64
}

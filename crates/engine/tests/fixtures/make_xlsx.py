"""Makes board.xlsx, the workbook the spreadsheet tests edit. Needs openpyxl."""
import datetime, sys
from openpyxl import Workbook
from openpyxl.chart import BarChart, Reference
from openpyxl.comments import Comment
from openpyxl.formatting.rule import CellIsRule
from openpyxl.styles import Font, PatternFill
from openpyxl.workbook.defined_name import DefinedName
from openpyxl.worksheet.datavalidation import DataValidation
from openpyxl.worksheet.table import Table

wb = Workbook()
s = wb.active
s.title = "Revenue"
rows = [["Region", "Q1", "Q2", "Total", "Share"], ["North", 1200, 1350.5], ["South", 800, 910], ["East", 640, 700.25]]
for r in rows:
    s.append(r)
for r in range(2, 5):
    s[f"D{r}"] = f"=SUM(B{r}:C{r})"
    s[f"E{r}"] = f"=D{r}/$D$6"
    s[f"E{r}"].number_format = "0.0%"
s["A6"], s["B6"], s["C6"], s["D6"] = "Total", "=SUM(B2:B4)", "=SUM(C2:C4)", "=SUM(D2:D4)"
for c in "ABCDE":
    s[f"{c}1"].font = Font(bold=True, color="FFFFFF")
    s[f"{c}1"].fill = PatternFill("solid", fgColor="1F4E79")
for r in range(2, 7):
    for c in "BCD":
        s[f"{c}{r}"].number_format = "#,##0.00"
s["A8"], s["B8"] = "Closed on", datetime.date(2026, 9, 30)
s["B8"].number_format = "d mmm yyyy"
s.merge_cells("A10:C10")
s["A10"] = "Prepared by finance"
s.freeze_panes = "B2"
s.column_dimensions["A"].width = 18
s.conditional_formatting.add("B2:C4", CellIsRule(operator="lessThan", formula=["$B$3"], fill=PatternFill("solid", bgColor="FFC7CE")))
dv = DataValidation(type="list", formula1='"Open,Closed"', allow_blank=True)
dv.add("B12")
s.add_data_validation(dv)
wb.defined_names["GrandTotal"] = DefinedName("GrandTotal", attr_text="Revenue!$D$6")
ch = BarChart()
ch.title = "Revenue by region"
ch.add_data(Reference(s, min_col=2, max_col=3, min_row=1, max_row=4), titles_from_data=True)
ch.set_categories(Reference(s, min_col=1, min_row=2, max_row=4))
s.add_chart(ch, "G2")
n = wb.create_sheet("Notes")
n["A1"], n["B1"] = "Item", "Value"
n["A2"], n["B2"] = "Total from Revenue", "=Revenue!D6*2"
n["A3"], n["B3"] = "Named", "=GrandTotal"
n["A2"].comment = Comment("Check with the controller", "Finance")
n.add_table(Table(displayName="Items", ref="A1:B3"))
wb.save(sys.argv[1])

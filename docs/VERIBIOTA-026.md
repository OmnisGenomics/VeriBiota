# Shared reaction plans

Uniform full-volume reactions that use only scalar parameters store one law with a site count. Species reads and writes advance by a site offset. Interfaces, masked domains and spatial parameter reads retain per-site binding. Work budgets still count logical sites. Dense compilation consumes shared first-order blocks directly and checks every coefficient for expanded blocks. The execution selector and public ABI are unchanged.

The CI fixture uses two opposing balanced reactions and checks mutations through both import paths. VB026 rows report sites, species count, execution tag, median JSON and native initialization milliseconds and percent reduction over ten alternating pairs. These are synthetic construction measurements only.

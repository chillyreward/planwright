"""Planwright's assistant service.

Every answer is a list of Planwright engine commands (``{"cmd", "params"}``), checked against the
design with the engine itself before it is returned. The app shows them as a suggestion and applies
them as one undo step only when the designer says so.
"""

__version__ = "0.1.0"

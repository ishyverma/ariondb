"""ArionDB: embedded memory for AI agents.

    import ariondb

    with ariondb.open("./memory.arion", "a long passphrase") as db:
        db.remember("ana", "Ana prefers window seats", entities=["Ana"])
        for hit in db.recall("ana", "which seat?", principals=["ana"]):
            print(hit["memory"]["text"], hit["why"])
"""
from __future__ import annotations

from os import PathLike, fspath
from typing import Any, Sequence

from ._native import ArionError, Native

__all__ = ["ArionError", "Db", "open"]


def _given(**kw: Any) -> dict[str, Any]:
    return {k: v for k, v in kw.items() if v is not None}


def _vector(v: Any) -> list[float] | None:
    """Accepts lists and anything with tolist(), such as NumPy arrays."""
    return v.tolist() if hasattr(v, "tolist") else None if v is None else list(v)


class Db:
    """An open database. Safe to use from several threads."""

    def __init__(self, path: str | PathLike[str], passphrase: str, **options: Any) -> None:
        self._db = Native(fspath(path), passphrase, options)

    def call(self, op: str, **args: Any) -> Any:
        """Runs any operation by name. The methods below are thin wrappers around it."""
        return self._db.call(op, args)

    def remember(self, scope: str, text: str, *, vector: Any = None, entities: Sequence[str] = (),
                 readers: Sequence[str] = (), source: str | None = None, metadata: dict[str, str] | None = None,
                 valid_from: int | None = None, valid_to: int | None = None, replaces: int | None = None) -> int:
        return self.call("remember", scope=scope, text=text, entities=list(entities), readers=list(readers), **_given(
            vector=_vector(vector), source=source, metadata=metadata,
            valid_from=valid_from, valid_to=valid_to, replaces=replaces))

    def remember_many(self, scope: str, items: Sequence[dict[str, Any]]) -> list[int]:
        fixed = [{**i, "vector": _vector(i["vector"])} if "vector" in i else i for i in items]
        return self.call("remember_many", scope=scope, items=fixed)

    def add_document(self, scope: str, name: str, text: str, *, entities: Sequence[str] = (), readers: Sequence[str] = (),
                     source: str | None = None, metadata: dict[str, str] | None = None,
                     passage_chars: int | None = None) -> list[int]:
        """Splits text or Markdown into passages. Adding the same name again replaces the document."""
        return self.call("add_document", scope=scope, name=name, text=text, entities=list(entities), readers=list(readers),
                         **_given(source=source, metadata=metadata, passage_chars=passage_chars))

    def link(self, scope: str, from_: str, relation: str, to: str, *, source_memory: int | None = None,
             readers: Sequence[str] = (), valid_from: int | None = None, valid_to: int | None = None,
             exclusive: bool = False) -> int:
        return self.call("link", scope=scope, relation=relation, to=to, readers=list(readers), exclusive=exclusive, **{
            "from": from_, **_given(source_memory=source_memory, valid_from=valid_from, valid_to=valid_to)})

    def end(self, scope: str, id: int, *, at: int | None = None) -> None:
        self.call("end", scope=scope, id=id, at=at)

    def recall(self, scope: str | Sequence[str], text: str = "", *, principals: Sequence[str], vector: Any = None, k: int = 10,
               hops: int = 1, ef: int = 64, as_of: int | None = None, valid_at: int | None = None) -> list[dict[str, Any]]:
        """Searches one scope, or a list of scopes together. In a list, scopes that do not exist are skipped."""
        where = {"scope": scope} if isinstance(scope, str) else {"scopes": list(scope)}
        return self.call("recall", **where, text=text, principals=list(principals), k=k, hops=hops, ef=ef,
                         **_given(vector=_vector(vector), as_of=as_of, valid_at=valid_at))

    def neighbors(self, scope: str, entity: str, *, principals: Sequence[str], hops: int = 1, limit: int = 100,
                  as_of: int | None = None, valid_at: int | None = None) -> list[dict[str, Any]]:
        return self.call("neighbors", scope=scope, entity=entity, hops=hops, limit=limit, principals=list(principals),
                         **_given(as_of=as_of, valid_at=valid_at))

    def get(self, scope: str, id: int, *, principals: Sequence[str], as_of: int | None = None,
            valid_at: int | None = None) -> dict[str, Any]:
        return self.call("get", scope=scope, id=id, principals=list(principals), **_given(as_of=as_of, valid_at=valid_at))

    def history(self, scope: str, id: int, *, principals: Sequence[str], as_of: int | None = None) -> list[dict[str, Any]]:
        return self.call("history", scope=scope, id=id, principals=list(principals), **_given(as_of=as_of))

    def forget_scope(self, scope: str) -> dict[str, Any]:
        return self.call("forget_scope", scope=scope)

    def forget_memory(self, scope: str, id: int) -> dict[str, Any]:
        return self.call("forget_memory", scope=scope, id=id)

    def verify_receipt(self, receipt: dict[str, Any], scope: str | None = None) -> bool:
        return self.call("verify_receipt", receipt=receipt, scope=scope)

    def verify(self) -> dict[str, int]:
        return self.call("verify")

    def audit(self, limit: int = 100) -> list[dict[str, Any]]:
        return self.call("audit", limit=limit)

    def scopes(self) -> list[str]:
        return self.call("scopes")

    def stats(self) -> dict[str, Any]:
        return self.call("stats")

    def compact(self) -> None:
        self.call("compact")

    def checkpoint(self) -> None:
        self.call("checkpoint")

    def close(self) -> None:
        self._db.close()

    def __enter__(self) -> Db:
        return self

    def __exit__(self, *_: object) -> None:
        self.close()


def open(path: str | PathLike[str], passphrase: str, **options: Any) -> Db:
    """Opens or creates a database. Options: durability, audit_reads, memtable_mb, cache_mb, embedder.

    embedder={"url": "http://localhost:11434/v1", "model": "...", "key": "..."} makes vectors for you, using any
    server with an OpenAI-style /embeddings address. Texts and questions are sent to it.
    """
    return Db(path, passphrase, **options)

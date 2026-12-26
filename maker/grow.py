"""Where the trainer puts its splats.

MCMC densification (Kheradmand et al. 2024) keeps a fixed number of splats. Every 100 steps the ones that
have faded out are moved onto others, picked by how solid they are. So splats go where splats already are.
A patch that starts with few, such as a glossy door where nothing could be matched between the photos,
stays a handful of big faint ones for good, however wrong it looks.

So half of them now go where the picture is wrong (after Rota Bulo et al. 2024, "Revisiting
Densification"). Each splat collects the error of the pixels it draws, by its share in them. The ones with
the most are split: cut into smaller ones, spread over the place the old one filled.

The other half are copies. On top of the original they would both chase the same pixels, so they are set apart,
towards the side with the fewest neighbours, and a new splat's first steps are as small as its short history
allows (after Qin et al. 2026, "Better Starts, Better Splats", arXiv 2612.21400; MIT code).
"""
from __future__ import annotations

import math


def turn(quats, v):
    """Vectors v [N,3] from each splat's own axes to the scene's."""
    import torch
    q = torch.nn.functional.normalize(quats, dim=1)
    w, u = q[:, :1], q[:, 1:]
    t = 2 * torch.linalg.cross(u, v)
    return v + w * t + torch.linalg.cross(u, t)


def share(o, n):
    """(opacity, size factor) of n splats in one place that look like a single one of opacity o (eq. 9 there)."""
    import torch
    o, n = o.double(), n.clamp(1, 12)
    new = 1 - (1 - o) ** (1 / n)
    total = torch.zeros_like(o)
    for i in range(1, int(n.max()) + 1):
        on = i <= n
        for k in range(i):
            total[on] += (-1) ** k * math.comb(i - 1, k) * new[on] ** (k + 1) / math.sqrt(k + 1)
    return new.float(), (o / total.clamp(min=1e-12)).float()


def _along_a_curve(x):
    """The order of points [N,3] along a Morton curve: near in it is mostly near in space."""
    import torch
    lo = x.amin(0)
    k = ((x - lo) / (x.amax(0) - lo).max().clamp(min=1e-12) * (2 ** 21 - 1)).long()
    for shift, mask in ((32, 0x1F00000000FFFF), (16, 0x1F0000FF0000FF), (8, 0x100F00F00F00F00F),
                        (4, 0x10C30C30C30C30C3), (2, 0x1249249249249249)):
        k = (k | (k << shift)) & mask
    return torch.argsort(k[:, 0] | (k[:, 1] << 1) | (k[:, 2] << 2))


def roomy(means, sizes, quats, alpha, at, most: int = 8, window: int = 12, chunk: int = 65536):
    """For the splats `at`: two offsets [M,3] in the plane of their long axes, one splat radius long. The first
    points where their neighbours leave the most room, the second across it. `alpha` 0 = doesn't count."""
    import torch
    near = []
    reach = torch.cat([torch.arange(-window, 0), torch.arange(1, window + 1)]).to(at.device)
    for shift in (0.0, 0.37):                                  # a second curve: each has its own blind seams
        # one far point moves the grid, so that the curve's seams fall elsewhere
        x = torch.cat([means, means.amin(0, keepdim=True) - shift * (means.amax(0) - means.amin(0)).max()])
        order = _along_a_curve(x)
        order = order[order < len(means)]
        rank = torch.empty_like(order)
        rank[order] = torch.arange(len(order), device=order.device)
        near.append((order, rank))
    first, second = [], []
    for me in at.split(chunk):
        him = torch.cat([o[(k[me][:, None] + reach).clamp(0, len(o) - 1)] for o, k in near], 1)      # [m,4 window]
        him = him.sort(1).values
        twice = torch.cat([torch.zeros_like(him[:, :1], dtype=torch.bool), him[:, 1:] == him[:, :-1]], 1)
        m, n = him.shape
        away = means[him] - means[me][:, None]
        back = lambda q, v: turn(q * q.new_tensor([1, -1, -1, -1]), v)
        mine = back(quats[me].repeat_interleave(n, 0), away.reshape(-1, 3)).reshape(m, n, 3)
        his = back(quats[him].reshape(-1, 4), away.reshape(-1, 3)).reshape(m, n, 3)
        bound = lambda t: torch.maximum(t, 0.05 * t.amax(-1, keepdim=True)).clamp(min=1e-12)
        size = sizes[me]
        far = 0.5 * ((mine / bound(size)[:, None]) ** 2 + (his / bound(sizes[him])) ** 2).sum(-1)
        w = alpha[him] * torch.exp(-far / 2) * ((far < 9) & (him != me[:, None]) & ~twice)
        w, top = w.topk(min(most, n), dim=1)
        axes = size.argsort(1, descending=True)[:, :2]
        long = size.gather(1, axes).clamp(min=1e-12)
        e = mine.gather(2, axes[:, None].expand(-1, n, -1)).gather(1, top[..., None].expand(-1, -1, 2)) / long[:, None]
        r = e.norm(dim=-1, keepdim=True)
        w = w * (r[..., 0] > 1e-6)
        x, y = (e / r.clamp(min=1e-8)).unbind(-1)
        a, b, c = (w * x * x).sum(1), (w * x * y).sum(1), (w * y * y).sum(1)
        clear = torch.sqrt((a - c) ** 2 + 4 * b ** 2) > 1e-6 * (a + c + 1)
        angle = torch.where(clear, 0.5 * torch.atan2(2 * b, a - c) + math.pi / 2, torch.zeros_like(a))
        for out, u in ((first, (angle.cos(), angle.sin())), (second, (-angle.sin(), angle.cos()))):
            v = torch.zeros_like(size).scatter(1, axes, torch.stack(u, 1) * long)
            out.append(turn(quats[me], v))
    return torch.cat(first), torch.cat(second)


class Growth:
    """Moves faded splats and adds new ones up to `cap`, until step `stop`."""

    def __init__(self, cap: int, stop: int, start: int = 500, every: int = 100, faint: float = 0.005,
                 noise: float = 5e5, by_error: float = 0.5, pieces: int = 4,
                 apart: float = 0.5):
        self.cap, self.stop, self.start, self.every, self.faint = cap, stop, start, every, faint
        self.noise, self.by_error, self.pieces = noise, by_error, pieces
        self.apart = apart                  # how far copies start from each other, in radii; 0 = on top
        self.error = self.width = self.age = None

    def settle(self, params, before, optimizers):
        """After an optimizer step, given the places from before it: shorten the steps of new splats. Adam
        divides by averages that take 1,000 steps to fill. It allows for that by the age of the whole table;
        for a splat made just now that comes out three times too far."""
        import torch
        if not self.apart or self.age is None:
            return
        with torch.no_grad():
            self.age += 1
            opt, now = optimizers["means"], params["means"]
            (b1, b2), t = opt.param_groups[0]["betas"], float(opt.state[now]["step"])
            young = (self.age < min(t, 10000)).nonzero()[:, 0]
            a = self.age[young].double()
            k = (1 - b1 ** t) / (1 - b1 ** a) * torch.sqrt((1 - b2 ** a) / (1 - b2 ** t))
            now[young] = before[young] + (now[young] - before[young]) * k.float()[:, None]

    def learn(self, error, width):
        """What one photo said: how wrong each splat's pixels are, and its radius in pixels (both [N])."""
        import torch
        if self.error is None or len(self.error) != len(error):
            self.error, self.width = torch.zeros_like(error), torch.zeros_like(width)
        self.error += error
        torch.maximum(self.width, width, out=self.width)

    def step(self, params, optimizers, step: int, lr: float, gone=None) -> dict | None:
        """After each optimizer step. `gone` says which splats are to be taken from where they are."""
        import torch
        told = None
        with torch.no_grad():
            if self.start < step < self.stop and step % self.every == 0:
                told = self._regrow(params, optimizers, gone)
                self.error = self.width = None
            size, o = torch.exp(params["scales"]), torch.sigmoid(params["opacities"])
            # faint splats wander, in proportion to their size, until they find something to show
            loose = torch.sigmoid(100 * (1 - o - 0.995))[:, None] * lr * self.noise
            params["means"].add_(turn(params["quats"], size ** 2 * torch.randn_like(size)) * loose)
        return told

    def _regrow(self, params, optimizers, gone) -> dict:
        import torch
        o = torch.sigmoid(params["opacities"])
        out = o <= self.faint
        if gone is not None:
            out = out | gone
        free = out.nonzero()[:, 0]
        n = len(o)
        more = max(0, min(self.cap, int(1.05 * n)) - n)
        want = len(free) + more
        told = {"faded or misplaced": len(free), "new": more, "split": 0}
        if not want or out.all():
            return told
        split = torch.zeros(n, dtype=torch.long, device=o.device)
        wrong = self.error
        if wrong is not None and len(wrong) == n and self.by_error:
            wrong = torch.where(out | (self.width < 3), 0, wrong)          # nothing to cut in a dot
            if (k := int(self.by_error * want)) and int((wrong > 0).sum()) >= 100:
                pick = torch.multinomial(wrong, k, replacement=True)
                split = torch.bincount(pick, minlength=n).clamp(max=self.pieces - 1)
        told["split"] = int(split.sum())
        copy = torch.bincount(torch.multinomial(torch.where(out, 0, o), want - told["split"], replacement=True),
                              minlength=n) if want > told["split"] else torch.zeros_like(split)
        copy[split > 0] = 0                                                # one thing at a time
        # every picked splat turns into 1 + count: itself changed, and its new ones behind each other
        rows, size, opac, place = [], params["scales"].clone(), params["opacities"].clone(), params["means"].clone()
        at = copy.nonzero()[:, 0]
        if len(at):
            new, factor = share(o[at], copy[at] + 1)
            opac[at] = torch.logit(new.clamp(self.faint, 1 - 1e-6))
            size[at] += torch.log(factor)[:, None]
            rows.append(at.repeat_interleave(copy[at]))
            if self.apart:
                p, q = roomy(params["means"], torch.exp(params["scales"]), params["quats"], torch.where(out, 0, o), at)
                group = copy[at] + 1
                which = torch.arange(len(at), device=at.device).repeat_interleave(copy[at])
                nth = torch.arange(len(which), device=at.device) - (torch.cumsum(copy[at], 0) - copy[at])[which] + 1
                turns = 2 * math.pi * nth / group[which]
                ring = self.apart * factor[which][:, None] * (turns.cos()[:, None] * p[which]
                                                              + 0.5 * turns.sin()[:, None] * q[which])
                moved = place[at[which]] + ring
                place[at] += self.apart * factor[:, None] * p              # their middle stays where it was
        at = split.nonzero()[:, 0]
        if len(at):
            size[at] -= torch.log(1.13 * torch.sqrt(split[at] + 1.0))[:, None]
            rows.append(at.repeat_interleave(split[at]))
        rows = torch.cat(rows)[:want]
        apart = split[rows] > 0
        was = torch.exp(params["scales"])
        jitter = lambda i: turn(params["quats"][i], was[i] * torch.randn_like(was[i]).clamp(-2, 2))
        where = place[rows].clone()
        if self.apart and bool((copy > 0).any()):
            where[:len(moved)] = moved[:len(where)]
        where[apart] += jitter(rows[apart])
        place[at] += jitter(at)
        fill, rest = rows[:len(free)], rows[len(free):]
        free = free[:len(fill)]
        changed = ((copy + split) > 0)
        changed[free] = True
        for name, opt in optimizers.items():
            old = params[name]
            p = {"means": place, "scales": size, "opacities": opac}.get(name, old.detach().clone())
            new = torch.cat([p, p[rest]])
            new[free] = p[fill]
            if name == "means":
                new[free], new[n:] = where[:len(fill)], where[len(fill):]
            new = torch.nn.Parameter(new)
            state = opt.state.pop(old, {})
            for key, v in state.items():
                if torch.is_tensor(v) and v.shape == old.shape:            # running averages start afresh
                    v = torch.cat([v, torch.zeros_like(v[:1]).expand(len(rest), *v.shape[1:])])
                    v[:n][changed] = 0
                    state[key] = v
            opt.param_groups[0]["params"] = [new]
            opt.state[new] = state
            params[name] = new
        age = torch.full((n,), math.inf, device=o.device) if self.age is None or len(self.age) != n else self.age
        age[changed] = math.inf
        age = torch.cat([age, torch.zeros(len(rest), device=o.device)])
        age[free] = 0
        self.age = age
        return told

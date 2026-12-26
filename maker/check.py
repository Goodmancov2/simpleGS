"""Whether gsplat works on this computer's card: draw something, and learn from the drawing. Ends with 0 if it does."""
import sys

import torch
from gsplat import rasterization

torch.manual_seed(0)
d, n = "cuda", 50_000
x = (torch.rand(n, 3, device=d) * 2 - 1 + torch.tensor([0, 0, 4.0], device=d)).requires_grad_()
K = torch.tensor([[1000.0, 0, 640], [0, 1000, 360], [0, 0, 1]], device=d)
im, alpha, info = rasterization(x, torch.randn(n, 4, device=d), torch.full((n, 3), 0.02, device=d), torch.full((n,), 0.6, device=d), torch.full((n, 4), 0.5, device=d),
                                torch.eye(4, device=d)[None], K[None], 1280, 720, packed=False, rasterize_mode="antialiased", eps2d=0.3)
im.mean().backward()
ok = im.shape == (1, 720, 1280, 4) and 0.4 < float(im[alpha[..., 0] > 0.9].mean()) < 0.6 and float(x.grad.abs().sum()) > 0 and info["radii"].shape[:2] == (1, n)
print("The trainer works on", torch.cuda.get_device_name() if ok else "nothing here")
sys.exit(not ok)
